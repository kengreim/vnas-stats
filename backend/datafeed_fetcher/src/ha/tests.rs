use super::*;
use futures::TryStreamExt;
use object_store::memory::InMemory;
use object_store::throttle::{ThrottleConfig, ThrottledStore};
use sqlx::{Connection, PgConnection, PgPool};

// Short synthetic windows for the original outage/replay fixtures.
const STRICT: GapLimits = GapLimits {
    trigger: TimeDelta::seconds(25),
    critical: TimeDelta::seconds(25),
};

fn at(seconds: i64) -> DateTime<Utc> {
    "2026-12-31T23:59:30Z".parse::<DateTime<Utc>>().unwrap() + TimeDelta::seconds(seconds)
}

fn poll(seconds: i64, version: i64) -> Poll {
    Poll {
        id: Uuid::now_v7(),
        captured: at(seconds),
        payload: serde_json::json!({"updatedAt": at(version), "controllers": []}),
    }
}

async fn put(store: &dyn ObjectStore, poll: &Poll) -> Result<()> {
    store.put(&poll.key(), poll.encode()?.into()).await?;
    Ok(())
}

#[tokio::test]
async fn backup_survives_restart_and_checks_both_seams() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = InMemory::new();
    let backup = Spool::open(dir.path().into()).await?;
    assert!(Spool::open(dir.path().into()).await.is_err());
    let first = poll(15, 0);
    backup.save(&first).await?;
    backup.save(&poll(30, 0)).await?;
    drop(backup);
    let backup = Spool::open(dir.path().into()).await?;
    assert!(backup.upload(&store).await?);
    assert_eq!(backup.files().await?.len(), 0);
    assert!(
        archive::window(&store, at(0), at(45), STRICT)
            .await
            .is_err()
    );
    put(&store, &poll(45, 45)).await?;
    put(&store, &poll(0, 0)).await?;
    let keys = archive::window(&store, at(0), at(45), STRICT).await?;
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[0], first.key());
    let restored = archive::get(&store, keys[0].clone()).await?;
    assert_eq!(restored.id, first.id);
    assert_eq!(restored.payload, first.payload);
    store.delete(&first.key()).await?;
    assert!(
        archive::window(&store, at(0), at(45), STRICT)
            .await
            .is_err()
    );
    assert!(Poll::decode(&first.encode()?, "wrong").is_err());
    Ok(())
}

async fn claim(pool: &PgPool) -> Result<Primary> {
    Primary::claim(PgConnection::connect_with(&pool.connect_options()).await?).await
}

async fn allowed(pool: &PgPool) -> Result<bool> {
    let mut tx = pool.begin().await?;
    let result = shared::ingestion::may_process(&mut tx).await?;
    tx.commit().await?;
    Ok(result)
}

#[sqlx::test(migrations = "../shared/migrations")]
#[ignore = "requires disposable PostgreSQL 18"]
async fn ha_replay(pool: PgPool) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let spool = Spool::open(dir.path().into()).await?;
    let store = InMemory::new();
    let previous = poll(0, 0);
    sqlx::query("INSERT INTO datafeed_queue VALUES ($1,$2,$3,$2)")
        .bind(previous.id)
        .bind(previous.captured)
        .bind(previous.payload)
        .execute(&pool)
        .await?;
    let mut primary = claim(&pool).await?;
    assert!(!allowed(&pool).await?);
    assert!(claim(&pool).await.is_err());
    let resumed = poll(60, 60);
    spool.save(&resumed).await?;
    let broken = poll(30, 0);
    put(&store, &poll(15, 0)).await?;
    store.put(&broken.key(), vec![0].into()).await?;
    put(&store, &poll(45, 45)).await?;
    put(&store, &poll(61, 60)).await?;
    assert!(primary.drain(&spool, &store, STRICT).await.is_err());
    drop(primary);
    assert!(!allowed(&pool).await?);
    assert_eq!(spool.files().await?.len(), 1);
    put(&store, &broken).await?;
    let mut primary = claim(&pool).await?;
    let throttle = ThrottleConfig {
        wait_get_per_call: Duration::from_millis(300),
        ..ThrottleConfig::default()
    };
    let store = ThrottledStore::new(store, throttle);
    let during_replay = async {
        sleep(Duration::from_millis(100)).await;
        assert!(!allowed(&pool).await?);
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM datafeed_queue")
                .fetch_one(&pool)
                .await?,
            1
        );
        spool.save(&poll(75, 60)).await
    };
    let (drained, ()) = tokio::try_join!(primary.drain(&spool, &store, STRICT), during_replay)?;
    assert!(drained && allowed(&pool).await?);
    assert_eq!(spool.files().await?.len(), 0);
    let times: Vec<DateTime<Utc>> =
        sqlx::query_scalar("SELECT created_at FROM datafeed_queue ORDER BY created_at")
            .fetch_all(&pool)
            .await?;
    assert_eq!(times, [0, 15, 30, 45, 60, 75].map(at));
    // Simulate a commit whose acknowledgement and spool cleanup were lost.
    drop(primary);
    sleep(Duration::from_millis(100)).await;
    assert!(!allowed(&pool).await?);
    spool.save(&resumed).await?;
    spool.save(&poll(90, 90)).await?;
    let mut primary = claim(&pool).await?;
    // Steady-state ingestion works with no backup coverage.
    primary.drain(&spool, &InMemory::new(), STRICT).await?;
    assert!(allowed(&pool).await?);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM datafeed_queue")
            .fetch_one(&pool)
            .await?,
        7
    );
    // Simulate a later outage during this same primary session.
    spool.save(&poll(180, 180)).await?;
    assert!(
        primary
            .drain(&spool, &InMemory::new(), STRICT)
            .await
            .is_err()
    );
    assert!(!allowed(&pool).await?);
    Ok(())
}

#[sqlx::test(migrations = "../shared/migrations")]
#[ignore = "requires disposable PostgreSQL 18"]
async fn ha_commit_failure(pool: PgPool) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let spool = Spool::open(dir.path().into()).await?;
    let store = InMemory::new();
    // The last poll can be much newer than the most recent distinct payload.
    sqlx::raw_sql(
        "INSERT INTO datafeed_payloads VALUES (
        uuidv7(), '2026-12-31 12:00Z', ''::bytea, 0, 'zstd', now());
        INSERT INTO datafeed_messages SELECT uuidv7(),uuidv7(),id,'2026-12-31 23:59:30Z',now()
        FROM datafeed_payloads;
        ALTER TABLE datafeed_ingestion ADD CONSTRAINT fail_release CHECK (NOT ready);",
    )
    .execute(&pool)
    .await?;
    let mut primary = claim(&pool).await?;
    spool.save(&poll(15, 15)).await?;
    assert!(primary.drain(&spool, &store, STRICT).await.is_err());
    drop(primary);
    assert!(!allowed(&pool).await?);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM datafeed_queue")
            .fetch_one(&pool)
            .await?,
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, DateTime<Utc>>("SELECT last_poll FROM datafeed_ingestion")
            .fetch_one(&pool)
            .await?,
        at(0)
    );
    sqlx::query("ALTER TABLE datafeed_ingestion DROP CONSTRAINT fail_release")
        .execute(&pool)
        .await?;
    let mut primary = claim(&pool).await?;
    assert!(primary.drain(&spool, &store, STRICT).await?);
    assert!(allowed(&pool).await?);
    // A different UUID before the checkpoint must never be silently deleted.
    spool.save(&poll(1, 1)).await?;
    assert!(primary.drain(&spool, &store, STRICT).await.is_err());
    assert_eq!(spool.files().await?.len(), 1);
    Ok(())
}

// Exercise the S3 transport and the same compressed object bytes as R2, with
// a minimal local S3 endpoint. No account credentials or live network required.
#[tokio::test]
#[ignore = "requires loopback sockets"]
async fn ha_s3_transport() -> Result<()> {
    use axum::{body::Bytes, http::HeaderMap};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let item = poll(15, 15);
    let key = item.key();
    let path = format!("/backup/{key}");
    let bytes = Arc::new(RwLock::new(Bytes::new()));
    let received = bytes.clone();
    let app = Router::new()
        .route(&path, get(move || async move {
            ([("ETag", "\"fixture\""), ("Last-Modified", "Thu, 31 Dec 2026 23:59:45 GMT")],
             bytes.read().clone())
        }).put(move |headers: HeaderMap, body: Bytes| async move {
            assert!(headers["authorization"].to_str().unwrap().contains("/auto/s3/aws4_request"));
            *received.write() = body;
            [("ETag", "\"fixture\"")]
        }))
        .route("/backup", get(move || async move {
            format!("<ListBucketResult><IsTruncated>false</IsTruncated><Contents><Key>{key}</Key><LastModified>2026-12-31T23:59:45Z</LastModified><Size>100</Size></Contents></ListBucketResult>")
        }));
    let server = tokio::spawn(async move { axum::serve(listener, app).await });
    let store = AmazonS3Builder::new()
        .with_endpoint(format!("http://{addr}"))
        .with_allow_http(true)
        .with_region("auto")
        .with_bucket_name("backup")
        .with_access_key_id("fixture")
        .with_secret_access_key("test-only")
        .build()?;
    put(&store, &item).await?;
    assert_eq!(
        store.list(None).try_next().await?.unwrap().location,
        item.key()
    );
    assert_eq!(
        archive::get(&store, item.key()).await?.payload,
        item.payload
    );
    server.abort();
    Ok(())
}

#[tokio::test]
async fn critical_gap_includes_both_boundaries() -> Result<()> {
    let limits = GapLimits::new(15, 65, 360)?;
    assert!(GapLimits::new(15, 65, 60).is_err());
    let store = InMemory::new();
    // Even an acceptable gap must wait for evidence of completed uploads.
    assert!(
        archive::window(&store, at(0), at(303), limits)
            .await
            .is_err()
    );
    put(&store, &poll(400, 400)).await?;
    // The longest known blip, when shared by both collectors, should pass.
    let end = at(303) + TimeDelta::microseconds(197_448);
    archive::window(&store, at(0), end, limits).await?;
    archive::window(&store, at(0), at(360), limits).await?;
    assert!(
        archive::window(&store, at(0), at(361), limits)
            .await
            .is_err()
    );
    put(&store, &poll(15, 15)).await?;
    assert!(
        archive::window(&store, at(0), at(390), limits)
            .await
            .is_err()
    );
    put(&store, &poll(380, 380)).await?;
    assert!(
        archive::window(&store, at(0), at(390), limits)
            .await
            .is_err()
    );
    put(&store, &poll(200, 200)).await?;
    assert_eq!(
        archive::window(&store, at(0), at(390), limits).await?.len(),
        3
    );
    Ok(())
}

#[sqlx::test(migrations = "../shared/migrations")]
#[ignore = "requires disposable PostgreSQL 18"]
async fn ha_critical_pause_preserves_later_polls(pool: PgPool) -> Result<()> {
    let limits = GapLimits::new(15, DEFAULT_TRIGGER_SECONDS, DEFAULT_CRITICAL_SECONDS)?;
    let dir = tempfile::tempdir()?;
    let spool = Spool::open(dir.path().into()).await?;
    let store = InMemory::new();
    let mut primary = claim(&pool).await?;
    // No bucket access is required for three missed cycles plus jitter.
    spool.save(&poll(0, 0)).await?;
    spool.save(&poll(65, 65)).await?;
    primary.drain(&spool, &store, limits).await?;
    assert!(allowed(&pool).await?);
    // Four missed cycles trigger recovery. Keep the gap's recovered poll.
    put(&store, &poll(100, 100)).await?;
    put(&store, &poll(141, 140)).await?;
    spool.save(&poll(140, 140)).await?;
    primary.drain(&spool, &store, limits).await?;
    put(&store, &poll(600, 600)).await?;
    spool.save(&poll(590, 590)).await?;
    let err = primary.drain(&spool, &store, limits).await.unwrap_err();
    assert!(err.to_string().contains("critical gap"), "{err}");
    drop(primary);
    assert!(!allowed(&pool).await?);
    spool.save(&poll(605, 605)).await?;
    spool.save(&poll(620, 620)).await?;
    assert_eq!(spool.files().await?.len(), 3);
    assert_eq!(
        sqlx::query_scalar::<_, DateTime<Utc>>("SELECT last_poll FROM datafeed_ingestion")
            .fetch_one(&pool)
            .await?,
        at(140)
    );
    // Repair coverage. Each remaining interval is below the critical limit.
    put(&store, &poll(365, 365)).await?;
    let mut primary = claim(&pool).await?;
    primary.drain(&spool, &store, limits).await?;
    assert!(allowed(&pool).await?);
    let times: Vec<DateTime<Utc>> =
        sqlx::query_scalar("SELECT created_at FROM datafeed_queue ORDER BY created_at")
            .fetch_all(&pool)
            .await?;
    // The upload at 141 confirmed the first window and is a real poll
    // inside the second window, even though its version repeats 140.
    assert_eq!(times, [0, 65, 100, 140, 141, 365, 590, 605, 620].map(at));
    assert_eq!(spool.files().await?.len(), 0);
    Ok(())
}
