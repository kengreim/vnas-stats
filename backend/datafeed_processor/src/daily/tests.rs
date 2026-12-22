use super::*;
use serde_json::Value;

const HISTORY: &str = include_str!("../../../data_api/src/v1/collection/history.sql");
const ORIGINAL: &str = include_str!("history_reference.sql");

async fn compare(pool: &PgPool) -> Result<Value, sqlx::Error> {
    // Same asOf and snapshot for both statements, even at midnight.
    let mut tx = pool.begin().await?;
    sqlx::raw_sql("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ; SET LOCAL TIME ZONE 'America/Los_Angeles'")
        .execute(&mut *tx).await?;
    let expected: Value = sqlx::query_scalar(ORIGINAL)
        .bind(COLLECTION_GAP_SECONDS)
        .fetch_one(&mut *tx)
        .await?;
    let actual: Value = sqlx::query_scalar(HISTORY)
        .bind(COLLECTION_GAP_SECONDS)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    assert_eq!(actual, expected);
    Ok(actual)
}

#[sqlx::test(migrations = "../shared/migrations")]
#[ignore = "requires disposable PostgreSQL 18"]
async fn daily_history(pool: PgPool) -> Result<(), sqlx::Error> {
    assert_eq!(compare(&pool).await?["checks"], 0);
    assert!(refresh_one(&pool).await?.is_none());
    // Include an update with an old source timestamp, an exactly 65s
    // interval, a duplicate poll, a completely empty day and a midnight
    // gap. Today's polls must stay live. Simulate a pre-migration database.
    sqlx::raw_sql(
        "BEGIN;
        SET LOCAL TIME ZONE 'UTC';
        INSERT INTO datafeed_payloads(id,updated_at,payload_compressed,original_size_bytes,created_at)
        VALUES (uuidv7(),current_date-20,'',0,current_date-4);
        INSERT INTO datafeed_messages (id,queue_id,payload_id,enqueued_at)
        SELECT uuidv7(),uuidv7(),id,current_date-4 + n * interval '1 second'
        FROM datafeed_payloads CROSS JOIN unnest(ARRAY[0,65,65,130.000001,86395,86500,259300,345600]) n;
        DELETE FROM datafeed_daily_stats;
        UPDATE datafeed_ingestion SET enabled=true,ready=false;
        COMMIT;"
    ).execute(&pool).await?;
    let before = compare(&pool).await?;
    assert_eq!(before["checks"], 8);
    assert_eq!(before["updates"], 1);
    assert_eq!(before["days"][25]["gaps"], 2);
    assert_eq!(before["days"][27]["checks"], 0);
    assert_eq!(before["days"][28]["longestSeconds"], 172800.0);
    assert!(refresh_one(&pool).await?.is_none());
    sqlx::raw_sql(
        "UPDATE datafeed_ingestion SET ready=true;
        INSERT INTO datafeed_queue(id,updated_at,payload) VALUES(uuidv7(),now(),'{}')",
    )
    .execute(&pool)
    .await?;
    assert!(refresh_one(&pool).await?.is_none());
    sqlx::query("DELETE FROM datafeed_queue")
        .execute(&pool)
        .await?;

    for _ in 0..4 {
        assert!(refresh_one(&pool).await?.is_some());
        compare(&pool).await?;
    }
    assert!(refresh_one(&pool).await?.is_none());

    // A late repeat repairs the gap at the start of a day without touching
    // the summary of the following day. A new version fills the empty day.
    sqlx::raw_sql("BEGIN;
        SET LOCAL TIME ZONE 'UTC';
        INSERT INTO datafeed_messages(id,queue_id,payload_id,enqueued_at)
        SELECT uuidv7(),uuidv7(),id,current_date-3 + interval '50 seconds'
        FROM datafeed_payloads;
        INSERT INTO datafeed_payloads(id,updated_at,payload_compressed,original_size_bytes,created_at)
        VALUES(uuidv7(),current_date-10,'',0,current_date-2);
        INSERT INTO datafeed_messages(id,queue_id,payload_id,enqueued_at)
        SELECT uuidv7(),uuidv7(),id,created_at FROM datafeed_payloads WHERE created_at=current_date-2;
        COMMIT;").execute(&pool).await?;
    let late = compare(&pool).await?;
    assert_eq!(late["days"][26]["gaps"], 0);
    assert_eq!(late["days"][27]["updates"], 1);
    assert_eq!(late["days"][28]["longestSeconds"], 86500.0);
    for _ in 0..2 {
        assert!(refresh_one(&pool).await?.is_some());
    }
    assert!(refresh_one(&pool).await?.is_none());
    compare(&pool).await?;

    // Keep all gaps in the totals, but return only the ten most recent.
    sqlx::query(
        "INSERT INTO datafeed_messages(id,queue_id,payload_id,enqueued_at)
        SELECT uuidv7(),uuidv7(),(SELECT id FROM datafeed_payloads LIMIT 1),
            ((now() AT TIME ZONE 'UTC')::date-1 + n * interval '2 minutes') AT TIME ZONE 'UTC'
        FROM generate_series(2,20) n",
    )
    .execute(&pool)
    .await?;
    assert!(refresh_one(&pool).await?.is_some());
    let result = compare(&pool).await?;
    assert_eq!(result["recentGaps"].as_array().unwrap().len(), 10);
    assert!(result["gapCount"].as_i64().unwrap() > 10);
    Ok(())
}

// Force the worker to begin while a backfilled repeat is still uncommitted.
// Its second statement must include the repeat after winning the row lock.
#[sqlx::test(migrations = "../shared/migrations")]
#[ignore = "requires disposable PostgreSQL 18"]
async fn poll_in_flight(pool: PgPool) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(
        "INSERT INTO datafeed_payloads(id,updated_at,payload_compressed,original_size_bytes,created_at)
         VALUES (uuidv7(),now()-interval '2 days','',0,(now() AT TIME ZONE 'UTC')::date - 1);
         INSERT INTO datafeed_messages(id,queue_id,payload_id,enqueued_at)
         SELECT uuidv7(),uuidv7(),id,created_at + n*interval '1 minute'
         FROM datafeed_payloads CROSS JOIN unnest(ARRAY[0,2]) n;",
    )
    .execute(&pool)
    .await?;
    let mut writer = pool.begin().await?;
    sqlx::query(
        "INSERT INTO datafeed_messages(id,queue_id,payload_id,enqueued_at)
         SELECT uuidv7(),uuidv7(),id,created_at+interval '1 minute' FROM datafeed_payloads",
    )
    .execute(&mut *writer)
    .await?;
    let commit_when_blocked = async {
        loop {
            let waiting: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM pg_stat_activity
                   WHERE datname=current_database() AND pg_backend_pid() = ANY(pg_blocking_pids(pid)))",
            ).fetch_one(&mut *writer).await?;
            if waiting {
                return writer.commit().await;
            }
            sqlx::query("SELECT pg_stat_clear_snapshot()")
                .execute(&mut *writer)
                .await?;
            sleep(Duration::from_millis(10)).await;
        }
    };
    let (day, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::try_join!(refresh_one(&pool), commit_when_blocked)
    })
    .await
    .expect("worker did not synchronize with the pending insert")?;
    assert!(day.is_some());
    assert!(refresh_one(&pool).await?.is_none());
    let result = compare(&pool).await?;
    assert_eq!(result["checks"], 3);
    assert_eq!(result["gapCount"], 0);
    Ok(())
}
