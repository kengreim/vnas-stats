use super::*;
use serde_json::{Value, json};
use sqlx::PgPool;

fn staffed(at: &str) -> Value {
    json!({"updatedAt":at, "controllers":[{
        "artccId":"ZOA","primaryFacilityId":"ZOA","primaryPositionId":"OAK",
        "role":"Controller","positions":[],"isActive":true,"isObserver":false,
        "loginTime":"2026-04-29T12:28:00Z","vatsimData":{"cid":"1234567","realName":"Fixture",
            "controllerInfo":"","userRating":"Controller1","requestedRating":"Controller1",
            "callsign":"OAK_CTR","facilityType":"Center","primaryFrequency":123450}
    }]})
}

async fn queue(pool: &PgPool, value: &Value, seconds: i32) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO datafeed_queue(id,updated_at,payload,created_at)
        VALUES(uuidv7(),($1::jsonb->>'updatedAt')::timestamptz,$1,
         '2026-04-29 12:30Z'::timestamptz + $2::integer*interval '1 second') RETURNING id",
    )
    .bind(value)
    .bind(seconds)
    .fetch_one(pool)
    .await
}

#[sqlx::test(migrations = "../shared/migrations")]
#[ignore = "requires disposable PostgreSQL 18"]
async fn quarantine_preserves_staffing_history_and_cadence(
    pool: PgPool,
) -> Result<(), sqlx::Error> {
    let status = RwLock::new(ProcessorStatus::default());
    let metrics = Metrics::default();
    let drain = || process_pending_datafeeds(&pool, &status, 10, &metrics);
    let opening = staffed("2026-04-29T12:30:00Z");
    queue(&pool, &opening, 0).await?;
    drain().await.unwrap();
    // April's empty snapshot, this time during an active Center session.
    let late = json!({"updatedAt":"2026-04-29T03:37:47.730217Z","controllers":[],
        "future":{"kept":[1,2,3]}});
    let first = queue(&pool, &late, 15).await?;
    queue(&pool, &staffed("2026-04-29T12:30:30Z"), 30).await?;
    // Failure after the stale insert must roll back both versions and leave both queued.
    sqlx::query(
        "ALTER TABLE session_activity_stats ADD CONSTRAINT fail_next
         CHECK (observed_at <= '2026-04-29 12:30Z')",
    )
    .execute(&pool)
    .await?;
    assert!(drain().await.is_err());
    let counts: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM datafeed_stale_payloads),
         (SELECT count(*) FROM datafeed_messages),(SELECT count(*) FROM datafeed_queue)",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(counts, (0, 1, 2));
    sqlx::query("ALTER TABLE session_activity_stats DROP CONSTRAINT fail_next")
        .execute(&pool)
        .await?;
    drain().await.unwrap();
    let second = queue(&pool, &late, 45).await?;
    let repeat = queue(&pool, &opening, 60).await?;
    drain().await.unwrap();
    assert_eq!(
        status.read().last_processed,
        Some("2026-04-29T12:30:30Z".parse().unwrap())
    );
    let stale: Vec<(Uuid, Value, i64, i64)> = sqlx::query_as(
        "SELECT queue_id, payload, extract(epoch FROM enqueued_at-'2026-04-29 12:30Z'::timestamptz)::bigint,
         extract(epoch FROM stale_high_water-'2026-04-29 12:30Z'::timestamptz)::bigint
         FROM datafeed_messages m JOIN datafeed_stale_payloads p ON p.updated_at=m.stale_updated_at
         WHERE payload_id IS NULL ORDER BY enqueued_at"
    )
    .fetch_all(&pool)
    .await?;
    assert_eq!(
        stale,
        [(first, late.clone(), 15, 0), (second, late, 45, 30)]
    );
    assert!(sqlx::query_scalar::<_, bool>(
        "SELECT payload_id IS NOT NULL AND stale_updated_at IS NULL AND stale_high_water IS NULL
         FROM datafeed_messages WHERE queue_id=$1"
    )
    .bind(repeat)
    .fetch_one(&pool)
    .await?);
    let counts: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM datafeed_stale_payloads),
         (SELECT count(*) FROM datafeed_payloads),(SELECT count(*) FROM datafeed_messages),
         (SELECT count(*) FROM session_activity_stats)",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(counts, (1, 2, 5, 2));
    let report: Value =
        sqlx::query_scalar(include_str!("../../data_api/src/v1/collection/history.sql"))
            .bind(shared::COLLECTION_GAP_SECONDS)
            .fetch_one(&pool)
            .await?;
    assert_eq!(report["checks"], 5);
    assert_eq!(report["updates"], 2);
    assert_eq!(report["longestSeconds"].as_f64(), Some(15.0));
    // A genuinely newer empty version must still close all three intervals.
    queue(
        &pool,
        &json!({"updatedAt":"2026-04-29T12:31:15Z","controllers":[]}),
        75,
    )
    .await?;
    drain().await.unwrap();
    for table in [
        "controller_sessions",
        "callsign_sessions",
        "position_sessions",
    ] {
        let durations: Vec<i64> = sqlx::query_scalar(&format!(
            "SELECT extract(epoch FROM duration)::bigint FROM {table}"
        ))
        .fetch_all(&pool)
        .await?;
        assert_eq!(durations, [75]);
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM datafeed_queue")
            .fetch_one(&pool)
            .await?,
        0
    );
    Ok(())
}

#[sqlx::test(migrations = "../shared/migrations")]
#[ignore = "requires disposable PostgreSQL 18"]
async fn stale_inputs_still_require_valid_consistent_payloads(
    pool: PgPool,
) -> Result<(), sqlx::Error> {
    let status = RwLock::new(ProcessorStatus::default());
    let metrics = Metrics::default();
    let drain = || process_pending_datafeeds(&pool, &status, 10, &metrics);
    queue(&pool, &staffed("2026-04-29T12:30:00Z"), 0).await?;
    drain().await.unwrap();
    let old = staffed("2026-04-29T03:00:00Z");
    let id = queue(&pool, &old, 15).await?;
    sqlx::query("UPDATE datafeed_queue SET updated_at=updated_at-interval '1 second'")
        .execute(&pool)
        .await?;
    assert!(
        matches!(drain().await, Err(BacklogProcessingError::TimestampMismatch(bad)) if bad == id)
    );
    sqlx::query("UPDATE datafeed_queue SET updated_at=updated_at+interval '1 second'")
        .execute(&pool)
        .await?;
    drain().await.unwrap();
    let conflict = queue(
        &pool,
        &json!({"updatedAt":"2026-04-29T03:00:00Z","controllers":[]}),
        30,
    )
    .await?;
    assert!(matches!(
        drain().await,
        Err(BacklogProcessingError::Query(crate::database::queries::QueryError::StaleConflict(bad)))
            if bad == conflict
    ));
    assert_eq!(
        sqlx::query_scalar::<_, Value>("SELECT payload FROM datafeed_stale_payloads")
            .fetch_one(&pool)
            .await?,
        old
    );
    assert_eq!(
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM datafeed_queue")
            .fetch_one(&pool)
            .await?,
        conflict
    );
    Ok(())
}
