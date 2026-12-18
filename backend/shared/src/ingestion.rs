//! The processor and the primary share this fence. Always take the row lock
//! first. Only a dedicated (never pooled) primary connection holds the session
//! lock. A processor probing an absent primary releases its probe at commit.
use sqlx::{PgConnection, Postgres, Transaction};

const PRIMARY: i64 = 0x764e_4153_4645_4544;

pub async fn claim(conn: &mut PgConnection) -> Result<bool, sqlx::Error> {
    use sqlx::Connection;
    let mut tx = conn.begin().await?;
    lock(&mut tx).await?;
    let owned: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(PRIMARY)
        .fetch_one(&mut *tx)
        .await?;
    if owned {
        sqlx::query(
            "UPDATE datafeed_ingestion SET enabled=true, ready=false,
            last_poll=COALESCE(last_poll, GREATEST(
              (SELECT max(created_at) FROM datafeed_queue),
              (SELECT max(enqueued_at) FROM datafeed_messages)))",
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(owned)
}

pub async fn lock(tx: &mut Transaction<'_, Postgres>) -> Result<(bool, bool), sqlx::Error> {
    sqlx::query_as("SELECT enabled, ready FROM datafeed_ingestion WHERE singleton FOR UPDATE")
        .fetch_one(&mut **tx)
        .await
}

pub async fn may_process(tx: &mut Transaction<'_, Postgres>) -> Result<bool, sqlx::Error> {
    let (enabled, ready) = lock(tx).await?;
    if !enabled || !ready {
        return Ok(!enabled);
    }
    sqlx::query_scalar("SELECT NOT pg_try_advisory_xact_lock($1)")
        .bind(PRIMARY)
        .fetch_one(&mut **tx)
        .await
}
