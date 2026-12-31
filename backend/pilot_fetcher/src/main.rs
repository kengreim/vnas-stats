//! Capture independently of controller ingestion, SQL, and R2 availability.
mod feed;
mod health;
mod poll;
mod spool;

use anyhow::{Context, Result, ensure};
use axum::{Router, routing::get};
use feed::Source;
use health::Health;
use object_store::{ObjectStore, aws::AmazonS3Builder};
use reqwest::Client;
use spool::{Pending, Spool};
use std::{env, path::PathBuf, sync::Arc, time::Duration};
use tokio::{
    sync::mpsc,
    time::{Instant, sleep},
};
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

async fn capture(
    source: Source,
    client: &Client,
    period: Duration,
    spool: Arc<Spool>,
    queue: mpsc::UnboundedSender<Pending>,
    health: Health,
    stop: CancellationToken,
) -> Result<()> {
    let mut anchor = None;
    while !stop.is_cancelled() {
        let start = Instant::now();
        let poll = poll::fetch(client, source, source.url(), anchor.as_ref()).await;
        // Commit before advancing the conditional GET validator. Finish any
        // in-flight capture on SIGTERM, even if R2 is currently unavailable.
        let dir = spool.clone();
        let (item, poll) =
            tokio::task::spawn_blocking(move || -> Result<_> { Ok((dir.save(&poll)?, poll)) })
                .await??;
        let failures = {
            let mut state = health.write();
            state.queued(&item);
            state.observe(&poll);
            state.consecutive_failures
        };
        if let Some(full) = poll.anchor(item.key.clone()) {
            anchor = Some(full);
        }
        if queue.send(item).is_err() {
            ensure!(stop.is_cancelled(), "uploader stopped");
            // The durable file will be picked up on restart.
            break;
        }
        tokio::select! {
            () = stop.cancelled() => break,
            () = sleep(poll::delay(period, start.elapsed(), failures, &poll)) => {}
        }
    }
    Ok(())
}

async fn deliver(
    source: Source,
    store: &dyn ObjectStore,
    mut queue: mpsc::UnboundedReceiver<Pending>,
    health: Health,
    stop: CancellationToken,
) -> Result<()> {
    // Only filenames and metadata live in memory. A blocked upload never
    // prevents the next capture. Each feed has its own ordered backlog.
    while let Some(item) = queue.recv().await {
        let mut retry = 2;
        loop {
            let result = tokio::select! {
                () = stop.cancelled() => return Ok(()),
                result = item.upload(store) => result,
            };
            match result {
                Ok(()) => {
                    let mut h = health.write();
                    if h.retrying {
                        info!(source = source.name(), "pilot archive delivery resumed");
                    }
                    h.uploaded(&item);
                    break;
                }
                Err(error) => {
                    health.write().retrying = true;
                    warn!(source=source.name(), %error, retry, "pilot archive upload blocked");
                    tokio::select! {
                        () = stop.cancelled() => return Ok(()),
                        () = sleep(Duration::from_secs(retry)) => {}
                    }
                    retry = (retry * 2).min(60);
                }
            }
        }
    }
    Ok(())
}

struct Collector {
    root: PathBuf,
    period: Duration,
    client: Client,
    store: Arc<dyn ObjectStore>,
}

impl Collector {
    async fn run(&self, source: Source, health: Health, stop: CancellationToken) -> Result<()> {
        let (dir, backlog) = Spool::open(&self.root, source)?;
        let (tx, rx) = mpsc::unbounded_channel();
        info!(
            source = source.name(),
            pending = backlog.len(),
            seconds = self.period.as_secs(),
            "starting pilot collection"
        );
        for item in backlog {
            health.write().queued(&item);
            tx.send(item).expect("receiver just created");
        }
        tokio::try_join!(
            capture(
                source,
                &self.client,
                self.period,
                Arc::new(dir),
                tx,
                health.clone(),
                stop.clone()
            ),
            deliver(source, self.store.as_ref(), rx, health, stop),
        )?;
        Ok(())
    }
}

fn required(name: &str) -> Result<String> {
    env::var(name)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .with_context(|| format!("missing {name}"))
}

fn feed_client() -> reqwest::Result<Client> {
    Client::builder()
        .user_agent("vNAS-Stats-pilot-fetcher/1.0 (+https://vnas-stats.com)")
        .timeout(Duration::from_secs(8))
        .connect_timeout(Duration::from_secs(4))
        .retry(reqwest::retry::never())
        .build()
}

async fn run() -> Result<()> {
    let seconds: u64 = env::var("PILOT_POLL_SECONDS")
        .unwrap_or_else(|_| "10".into())
        .parse()?;
    ensure!(
        (5..=30).contains(&seconds),
        "PILOT_POLL_SECONDS must be 5..=30"
    );
    let endpoint = required("PILOT_R2_ENDPOINT")?;
    ensure!(
        endpoint.starts_with("https://"),
        "use the HTTPS R2 S3 endpoint"
    );
    let store = AmazonS3Builder::new()
        .with_endpoint(endpoint)
        .with_region("auto")
        .with_bucket_name(required("PILOT_R2_BUCKET")?)
        .with_access_key_id(required("PILOT_R2_ACCESS_KEY_ID")?)
        .with_secret_access_key(required("PILOT_R2_SECRET_ACCESS_KEY")?)
        .build()?;
    let collector = Collector {
        root: env::var_os("PILOT_SPOOL")
            .map_or_else(|| PathBuf::from("/var/lib/vnas-pilots"), PathBuf::from),
        period: Duration::from_secs(seconds),
        client: feed_client()?,
        store: Arc::new(store),
    };
    let network = Health::default();
    let radios = Health::default();
    let status = (network.clone(), radios.clone());
    let app = Router::new()
        .route("/live", get(|| async { "running" }))
        .route("/health", get(move || health::response(status.0, status.1)));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:3000").await?;
    let stop = CancellationToken::new();
    let signal = stop.clone();
    tokio::spawn(async move { shared::shutdown_listener(Some(signal)).await });
    let http = axum::serve(listener, app).with_graceful_shutdown(stop.clone().cancelled_owned());
    tokio::try_join!(
        collector.run(Source::Network, network, stop.clone()),
        collector.run(Source::Transceivers, radios, stop),
        async { http.await.context("health server") },
    )?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let telemetry = if env::var_os("OTEL_EXPORTER_OTLP_ENDPOINT").is_some() {
        Some(shared::init_tracing_and_oltp("pilot_fetcher")?)
    } else {
        shared::init_console_logging()?;
        None
    };
    let result = run().await;
    if let Err(e) = &result {
        error!(error=%e, "pilot collector stopped");
    }
    if let Some((traces, metrics)) = telemetry {
        let _ = traces.shutdown();
        let _ = metrics.shutdown();
    }
    result
}

#[cfg(test)]
mod tests;
