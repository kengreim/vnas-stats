use super::*;
use crate::poll::Outcome;

#[tokio::test]
#[ignore = "explicit live feed smoke check, aggregate output only, no storage"]
async fn public_feed_smoke() -> Result<()> {
    let client = feed_client()?;
    let check = async |source: Source| {
        let mut previous = None;
        for _ in 0..4 {
            let start = Instant::now();
            let p = poll::fetch(&client, source, source.url(), previous.as_ref()).await;
            let (kind, m) = match &p.outcome {
                Outcome::Snapshot { metadata, .. } => ("snapshot", metadata),
                Outcome::Repeat { metadata, .. } => ("repeat", metadata),
                Outcome::Failure { error } => anyhow::bail!("{source:?} {error} {:?}", p.status),
            };
            let size = zstd::encode_all(serde_json::to_vec(&p)?.as_slice(), 3)?.len();
            eprintln!(
                "{source:?} {kind} {:?} rows={} bytes={size} version={:?} received={} age={:?}",
                p.status, m.rows, m.version, p.received, p.cache_age_seconds
            );
            if let Some(full) = p.anchor("smoke".into()) {
                previous = Some(full);
            }
            sleep(Duration::from_secs(10).saturating_sub(start.elapsed())).await;
        }
        Ok::<(), anyhow::Error>(())
    };
    tokio::try_join!(check(Source::Network), check(Source::Transceivers))?;
    Ok(())
}

use axum::http::{HeaderMap, StatusCode};
use chrono::{TimeDelta, Utc};
use object_store::{memory::InMemory, path::Path};
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};
use tempfile::tempdir;

const MODIFIED: &str = "Thu, 31 Dec 2026 13:00:00 GMT";

fn fixture() -> Value {
    json!({
        "general":{"update_timestamp":"2026-12-31T23:59:55.1234567Z","name":"PRIVATE"},
        "pilots":[
            {"callsign":"TEST1","cid":1,"name":"PRIVATE","latitude":30.0,
             "server":"PRIVATE","logon_time":"2026-12-31T21:00:00Z","last_updated":"2026-12-31T23:59:54Z",
             "flight_plan":{"revision_id":123,"remarks":"PRIVATE","route":"DCT","extra":"PRIVATE"}},
            {"callsign":"TEST2","cid":2,"flight_plan":null,"simulator":{"name":"PRIVATE"}}],
        "controllers":[{"name":"PRIVATE"}]
    })
}

fn network_poll() -> poll::Poll {
    let snapshot = feed::project(Source::Network, fixture().to_string().as_bytes()).unwrap();
    poll::Poll {
        schema: 1,
        source: Source::Network,
        id: uuid::Uuid::now_v7(),
        started: Utc::now(),
        received: Utc::now(),
        status: Some(200),
        retry_after_seconds: None,
        cache_age_seconds: None,
        outcome: Outcome::Snapshot {
            metadata: poll::Metadata {
                version: Some(Utc::now()),
                rows: 2,
                rejected_rows: 0,
                digest: snapshot.digest,
                last_modified: Some(MODIFIED.into()),
            },
            data: snapshot.data,
        },
    }
}

#[test]
fn network_projection_is_private_and_preserves_unfiled_traffic() {
    let snapshot = feed::project(Source::Network, fixture().to_string().as_bytes()).unwrap();
    assert_eq!(
        snapshot.version.unwrap().timestamp_subsec_nanos(),
        123456700
    );
    assert_eq!(snapshot.rows, 2);
    assert!(!snapshot.data.to_string().contains("PRIVATE"));
    assert_eq!(
        snapshot.data["pilots"][0]["flight_plan"]["revision_id"],
        123
    );
    assert_eq!(snapshot.data["pilots"][1]["flight_plan"], Value::Null);
    assert!(feed::project(Source::Network, br#"{"general":{},"pilots":[]}"#).is_err());
}

#[test]
fn radio_projection_keeps_both_radios_and_unmatched_clients() {
    let radios = json!([{"callsign":"TEST1","shoutLineIds":["PRIVATE"],
      "transceivers":[{"id":0,"frequency":121500000,"heightMslM":22,"other":"PRIVATE"},
                      {"id":1,"frequency":120100000}]},{"callsign":"TEST3","transceivers":[]}]);
    let snapshot = feed::project(Source::Transceivers, radios.to_string().as_bytes()).unwrap();
    assert_eq!(snapshot.rows, 2);
    assert!(snapshot.version.is_none());
    assert_eq!(snapshot.data[0]["transceivers"][1]["frequency"], 120100000);
    assert_eq!(snapshot.data[1]["transceivers"], json!([]));
    assert!(!snapshot.data.to_string().contains("PRIVATE"));
}

#[test]
fn polling_uses_request_start_and_honors_backoff() {
    let mut p = network_poll();
    let sec = Duration::from_secs;
    assert_eq!(poll::delay(sec(10), sec(3), 0, &p), sec(7));
    assert_eq!(poll::delay(sec(10), sec(2), 4, &p), sec(40));
    p.status = Some(429);
    assert_eq!(poll::delay(sec(10), sec(1), 1, &p), sec(60));
    p.retry_after_seconds = Some(134);
    assert_eq!(poll::delay(sec(10), sec(1), 1, &p), sec(134));
    assert_eq!(poll::retry_after("120", SystemTime::now()), Some(120));
    assert_eq!(
        poll::retry_after("Thu, 01 Jan 1970 00:00:30 GMT", UNIX_EPOCH),
        Some(31)
    );
}

#[tokio::test]
async fn restart_replays_the_same_keys_and_rolls_to_a_new_utc_partition() -> Result<()> {
    let dir = tempdir()?;
    let store = InMemory::new();
    let (spool, _) = Spool::open(dir.path(), Source::Network)?;
    assert!(Spool::open(dir.path(), Source::Network).is_err());
    let mut p = network_poll();
    p.started = "2026-12-31T23:59:59.000001Z".parse()?;
    let first = spool.save(&p)?;
    let key = Path::from(first.key.clone());
    assert!(first.key.contains("/2026/12/31/23/"));
    let mut next = network_poll();
    next.started = p.started + TimeDelta::seconds(10);
    assert!(spool.save(&next)?.key.contains("/2027/01/01/00/"));
    // Simulate a PUT that got through but lost its acknowledgement.
    store.put(&key, "partial".into()).await?;
    drop(spool);
    let (spool, pending) = Spool::open(dir.path(), Source::Network)?;
    assert_eq!(pending.len(), 2);
    assert_eq!(pending[0].key, first.key);
    for item in pending {
        item.upload(&store).await?;
    }
    let bytes = store.get(&key).await?.bytes().await?;
    let record: Value = serde_json::from_slice(&zstd::decode_all(&bytes[..])?)?;
    assert_eq!(record["id"], p.id.to_string());
    assert_eq!(record["outcome"], "snapshot");
    assert!(!record.to_string().contains("PRIVATE"));
    drop(spool);
    assert!(Spool::open(dir.path(), Source::Network)?.1.is_empty());
    Ok(())
}

#[tokio::test]
async fn corrupt_spool_file_is_never_acknowledged() -> Result<()> {
    let dir = tempdir()?;
    let (spool, _) = Spool::open(dir.path(), Source::Network)?;
    let item = spool.save(&network_poll())?;
    let path = dir
        .path()
        .join("network")
        .join(item.key.rsplit('/').next().unwrap());
    std::fs::write(&path, b"bad")?;
    assert!(item.upload(&InMemory::new()).await.is_err());
    assert!(path.exists());
    Ok(())
}

#[tokio::test]
async fn health_requires_both_feeds_and_fresh_delivery() -> Result<()> {
    let dir = tempdir()?;
    let (spool, _) = Spool::open(dir.path(), Source::Network)?;
    let mut p = network_poll();
    let network = Health::default();
    let radios = Health::default();
    let item = spool.save(&p)?;
    for state in [&network, &radios] {
        assert_eq!(
            health::response(network.clone(), radios.clone()).await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
        let mut h = state.write();
        h.queued(&item);
        h.observe(&p);
        h.uploaded(&item);
    }
    assert_eq!(
        health::response(network.clone(), radios.clone()).await.0,
        StatusCode::OK
    );
    assert!(!network.read().healthy(Utc::now() + TimeDelta::seconds(66)));
    if let Outcome::Snapshot { metadata, .. } = &mut p.outcome {
        metadata.version = Some(Utc::now() - TimeDelta::minutes(5));
    }
    network.write().observe(&p);
    assert!(!network.read().healthy(Utc::now()));
    Ok(())
}

#[tokio::test]
async fn http_repeats_conflicts_errors_and_midnight() -> Result<()> {
    use axum::{Json, http::header};
    let app = Router::new()
        .route(
            "/conditional",
            get(|headers: HeaderMap| async move {
                if headers
                    .get(header::IF_MODIFIED_SINCE)
                    .is_some_and(|v| v == MODIFIED)
                {
                    return (
                        StatusCode::NOT_MODIFIED,
                        [(header::LAST_MODIFIED, MODIFIED)],
                        String::new(),
                    );
                }
                (
                    StatusCode::OK,
                    [(header::LAST_MODIFIED, MODIFIED)],
                    fixture().to_string(),
                )
            }),
        )
        .route("/same", get(|| async { Json(fixture()) }))
        .route(
            "/changed",
            get(|| async {
                let mut body = fixture();
                body["pilots"][0]["latitude"] = json!(31.0);
                Json(body)
            }),
        )
        .route("/bad", get(|| async { "PRIVATE" }))
        .route(
            "/limited",
            get(|| async {
                (
                    StatusCode::TOO_MANY_REQUESTS,
                    [(header::RETRY_AFTER, "100")],
                    "PRIVATE",
                )
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let origin = format!("http://{}", listener.local_addr()?);
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = feed_client()?;
    let check = async |path: &str, anchor: Option<&poll::Anchor>| {
        poll::fetch(
            &client,
            Source::Network,
            &format!("{origin}/{path}"),
            anchor,
        )
        .await
    };
    let first = check("conditional", None).await;
    let mut anchor = first.anchor("first".into()).unwrap();
    let second = check("conditional", Some(&anchor)).await;
    assert_eq!(second.status, Some(304));
    assert_ne!(first.id, second.id);
    for p in [second, check("same", Some(&anchor)).await] {
        assert!(matches!(p.outcome,Outcome::Repeat{snapshot_key,..} if snapshot_key=="first"));
    }
    let conflict = check("changed", Some(&anchor)).await;
    assert!(matches!(conflict.outcome, Outcome::Snapshot { .. }));
    let limited = check("limited", Some(&anchor)).await;
    assert_eq!(limited.retry_after_seconds, Some(100));
    for p in [limited, check("bad", None).await] {
        assert!(matches!(p.outcome, Outcome::Failure { .. }));
        assert!(!serde_json::to_string(&p)?.contains("PRIVATE"));
    }
    anchor.started -= TimeDelta::days(1);
    assert!(matches!(
        check("conditional", Some(&anchor)).await.outcome,
        Outcome::Snapshot { .. }
    ));
    server.abort();
    Ok(())
}

#[tokio::test]
async fn s3_verification_failure_preserves_order_and_files() -> Result<()> {
    use axum::body::Bytes;
    use parking_lot::Mutex;
    let dir = tempdir()?;
    let (spool, _) = Spool::open(dir.path(), Source::Network)?;
    let first = spool.save(&network_poll())?;
    let first_key = first.key.clone();
    let mut second = network_poll();
    second.started += TimeDelta::seconds(10);
    let second = spool.save(&second)?;
    let second_key = second.key.clone();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let writes = requests.clone();
    let reads = requests.clone();
    let app = Router::new().route(
        "/pilots/{*key}",
        axum::routing::put(
            move |axum::extract::Path(key): axum::extract::Path<String>,
                  headers: HeaderMap,
                  body: Bytes| async move {
                assert!(
                    headers["authorization"]
                        .to_str()
                        .unwrap()
                        .contains("/auto/s3/aws4_request")
                );
                writes.lock().push((key, body));
                [("ETag", "\"test\"")]
            },
        )
        .head(move || async move {
            let saved = reads.lock();
            let size = if saved.len() == 1 {
                0
            } else {
                saved.last().unwrap().1.len()
            };
            [
                ("ETag", "\"test\"".to_owned()),
                ("Last-Modified", MODIFIED.to_owned()),
                ("Content-Length", size.to_string()),
            ]
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let store = AmazonS3Builder::new()
        .with_endpoint(format!("http://{}", listener.local_addr()?))
        .with_allow_http(true)
        .with_region("auto")
        .with_bucket_name("pilots")
        .with_access_key_id("test")
        .with_secret_access_key("fixture")
        .build()?;
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let health = Health::default();
    let (tx, rx) = mpsc::unbounded_channel();
    for pending in [first, second] {
        health.write().queued(&pending);
        tx.send(pending)?;
    }
    drop(tx);
    let upload = deliver(
        Source::Network,
        &store,
        rx,
        health.clone(),
        CancellationToken::new(),
    );
    let progress = async {
        while !health.read().retrying {
            sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(health.read().pending, 2);
        assert_eq!(
            std::fs::read_dir(dir.path().join("network"))?
                .flatten()
                .filter(|f| f.file_name().to_string_lossy().ends_with(".zst"))
                .count(),
            2
        );
        Ok::<(), anyhow::Error>(())
    };
    tokio::time::timeout(Duration::from_secs(8), async {
        tokio::try_join!(upload, progress)
    })
    .await??;
    assert!(!health.read().retrying);
    assert_eq!(health.read().pending, 0);
    let requests = requests.lock();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[0].0, first_key);
    assert_eq!(requests[1], requests[0]);
    assert_eq!(requests[2].0, second_key);
    server.abort();
    Ok(())
}

#[test]
fn partial_feeds_preserve_valid_records_without_becoming_false_empty_feeds() {
    let mut data = fixture();
    data["pilots"][1]["cid"] = Value::Null;
    let p = feed::project(Source::Network, data.to_string().as_bytes()).unwrap();
    assert_eq!((p.rows, p.rejected_rows), (1, 1));
    assert_eq!(p.data["pilots"][0]["callsign"], "TEST1");
    assert!(!p.data.to_string().contains("PRIVATE"));
    let t = feed::project(
        Source::Transceivers,
        br#"[{},{"callsign":"TEST1","transceivers":[]}]"#,
    )
    .unwrap();
    assert_eq!((t.rows, t.rejected_rows), (1, 1));
    assert!(feed::project(Source::Transceivers, br#"[{}]"#).is_err());
    assert_eq!(feed::project(Source::Transceivers, b"[]").unwrap().rows, 0);
}
