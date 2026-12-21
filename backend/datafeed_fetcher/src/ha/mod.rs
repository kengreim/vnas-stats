//! Optional primary and backup roles of the existing fetcher binary.
mod alerts;
mod archive;
mod audit;
mod primary;

use anyhow::{Context, Result, ensure};
use archive::Poll;
use axum::{Router, http::StatusCode, routing::get};
use chrono::{DateTime, TimeDelta, Utc};
use object_store::{ObjectStore, aws::AmazonS3Builder};
use parking_lot::RwLock;
use primary::Primary;
use std::{env, path::PathBuf, sync::Arc, time::Duration};
use tokio::{fs, io::AsyncWriteExt, sync::Notify, time::sleep};
use tracing::{info, warn};
use uuid::Uuid;

const DEFAULT_TRIGGER_SECONDS: u64 = 65;
const DEFAULT_CRITICAL_SECONDS: u64 = 360;

#[derive(Clone, Copy)]
struct GapLimits {
    trigger: TimeDelta,
    critical: TimeDelta,
}

impl GapLimits {
    fn new(interval: u64, trigger: u64, critical: u64) -> Result<Self> {
        ensure!(
            interval > 0 && interval < trigger && trigger <= critical && critical <= 3600,
            "require 0 < polling interval < VNAS_R2_GAP_SECONDS <= VNAS_R2_CRITICAL_GAP_SECONDS <= 3600"
        );
        Ok(Self {
            trigger: TimeDelta::seconds(i64::try_from(trigger)?),
            critical: TimeDelta::seconds(i64::try_from(critical)?),
        })
    }
}

struct Spool {
    dir: PathBuf,
    _lock: std::fs::File,
    pending: Notify,
}

impl Spool {
    async fn open(dir: PathBuf) -> Result<Self> {
        fs::create_dir_all(&dir).await?;
        let lock = std::fs::File::create(dir.join(".lock"))?;
        lock.try_lock().context("spool already in use")?;
        Ok(Self {
            dir,
            _lock: lock,
            pending: Notify::new(),
        })
    }

    async fn save(&self, poll: &Poll) -> Result<()> {
        let bytes = poll.encode()?;
        let tmp = self.dir.join(".writing");
        let mut file = fs::File::create(&tmp).await?;
        file.write_all(&bytes).await?;
        file.sync_all().await?;
        fs::rename(tmp, self.dir.join(poll.filename())).await?;
        fs::File::open(&self.dir).await?.sync_all().await?;
        self.pending.notify_one();
        Ok(())
    }

    async fn files(&self) -> Result<Vec<String>> {
        let mut entries = fs::read_dir(&self.dir).await?;
        let mut files = Vec::new();
        while let Some(entry) = entries.next_entry().await? {
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("invalid filename"))?;
            if name.ends_with(".json.zst") {
                files.push(name);
            }
        }
        files.sort_unstable();
        Ok(files)
    }

    async fn read(&self, name: &str) -> Result<(Vec<u8>, Poll)> {
        let bytes = fs::read(self.dir.join(name)).await?;
        let poll = Poll::decode(&bytes, name)?;
        Ok((bytes, poll))
    }

    async fn remove(&self, name: &str) -> Result<()> {
        fs::remove_file(self.dir.join(name)).await?;
        Ok(())
    }

    async fn upload(&self, store: &dyn ObjectStore) -> Result<bool> {
        let files = self.files().await?;
        for file in &files {
            let (bytes, poll) = self.read(file).await?;
            store.put(&poll.key(), bytes.into()).await?;
            self.remove(file).await?;
        }
        Ok(!files.is_empty())
    }
}

#[derive(Default)]
struct Health {
    captured: Option<DateTime<Utc>>,
    delivered: Option<DateTime<Utc>>,
    retrying: bool,
}

async fn capture(spool: &Spool, health: &RwLock<Health>, interval: Duration) -> Result<()> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .build()?;
    loop {
        match super::fetch_datafeed(&client).await {
            Ok((payload, _)) => {
                let captured =
                    DateTime::from_timestamp_micros(Utc::now().timestamp_micros()).unwrap();
                let poll = Poll {
                    id: Uuid::now_v7(),
                    captured,
                    payload,
                };
                ensure!(
                    health.read().captured.is_none_or(|t| captured > t),
                    "capture clock moved backwards"
                );
                spool.save(&poll).await?;
                health.write().captured = Some(captured);
            }
            Err(e) => warn!(error = %e, "vNAS poll failed"),
        }
        sleep(interval).await;
    }
}

async fn deliver(
    spool: &Spool,
    health: &RwLock<Health>,
    store: &dyn ObjectStore,
    database: Option<&str>,
    limits: GapLimits,
) -> Result<()> {
    let mut primary = None;
    loop {
        let result = async {
            if let Some(url) = database {
                if primary.is_none() {
                    primary = Some(Primary::connect(url).await?);
                }
                // Include a current live poll before releasing any old spool.
                if health
                    .read()
                    .captured
                    .is_none_or(|t| Utc::now() - t > limits.trigger)
                {
                    return Ok(false);
                }
                primary.as_mut().unwrap().drain(spool, store, limits).await
            } else {
                spool.upload(store).await
            }
        }
        .await;
        match result {
            Ok(true) => {
                let mut h = health.write();
                h.delivered = Some(Utc::now());
                h.retrying = false;
            }
            Ok(false) => {}
            Err(error) => {
                primary = None; // release ownership and discard private staging
                health.write().retrying = true;
                warn!(%error, "delivery blocked, retrying in 10 seconds");
                sleep(Duration::from_secs(10)).await;
                continue;
            }
        }
        tokio::select! {
            () = spool.pending.notified() => {},
            () = sleep(Duration::from_secs(5)) => {},
        }
    }
}

fn variable(name: &str) -> Result<String> {
    env::var(name).with_context(|| format!("missing {name}"))
}

fn seconds(name: &str, default: u64) -> Result<u64> {
    Ok(env::var(name).map_or(Ok(default), |s| s.parse())?)
}

pub(super) async fn run(role: &str) -> Result<()> {
    let database = match role {
        "primary" => Some(shared::load_config()?.postgres.connection_string),
        "backup" => None,
        _ => anyhow::bail!("VNAS_R2_ROLE must be primary or backup"),
    };
    let interval = seconds("VNAS_STATS__FETCHER__INTERVAL_SECONDS", 15)?;
    let trigger = seconds("VNAS_R2_GAP_SECONDS", DEFAULT_TRIGGER_SECONDS)?;
    let critical = seconds(
        "VNAS_R2_CRITICAL_GAP_SECONDS",
        DEFAULT_CRITICAL_SECONDS.max(trigger),
    )?;
    let limits = GapLimits::new(interval, trigger, critical)?;
    // Health checks track poll cadence independently of the recovery policy.
    let freshness = TimeDelta::seconds(i64::try_from(interval)? * 5);
    let store = AmazonS3Builder::new()
        .with_endpoint(variable("VNAS_R2_ENDPOINT")?)
        .with_region("auto")
        .with_bucket_name(variable("VNAS_R2_BUCKET")?)
        .with_access_key_id(variable("VNAS_R2_ACCESS_KEY_ID")?)
        .with_secret_access_key(variable("VNAS_R2_SECRET_ACCESS_KEY")?)
        .build()?;
    let spool = Spool::open(PathBuf::from(variable("VNAS_R2_SPOOL")?).join(role)).await?;
    let health = Arc::new(RwLock::new(Health::default()));
    let status = health.clone();
    let app = Router::new()
        .route(
            "/health",
            get(move || async move {
                let h = status.read();
                let fresh = |t: DateTime<Utc>| Utc::now() - t < freshness;
                let ok =
                    !h.retrying && h.captured.is_some_and(fresh) && h.delivered.is_some_and(fresh);
                (
                    if ok {
                        StatusCode::OK
                    } else {
                        StatusCode::SERVICE_UNAVAILABLE
                    },
                    format!(
                        "captured={:?} delivered={:?} retrying={}",
                        h.captured, h.delivered, h.retrying
                    ),
                )
            }),
        )
        .route("/live", get(|| async { "running" }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:3000").await?;
    info!(
        role,
        interval, trigger, critical, "starting durable datafeed collection"
    );
    tokio::select! {
        () = async {
            alerts::run(database.as_deref()).await;
            std::future::pending::<()>().await;
        } => unreachable!(),
        result = capture(&spool, &health, Duration::from_secs(interval)) => result,
        result = deliver(&spool, &health, &store, database.as_deref(), limits) => result,
        result = axum::serve(listener, app) => Ok(result?),
        () = shared::shutdown_listener(None) => Ok(()),
    }
}

#[cfg(test)]
mod tests;
