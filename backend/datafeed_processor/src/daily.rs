//! Maintain closed UTC days in small independent transactions. Never make
//! queue processing wait for the historical backfill to finish.
use chrono::NaiveDate;
use shared::COLLECTION_GAP_SECONDS;
use sqlx::PgPool;
use tokio::time::{Duration, sleep};
use tracing::{info, warn};

pub async fn run(pool: PgPool) {
    let mut completed = 0;
    loop {
        match refresh_one(&pool).await {
            Ok(Some(day)) => {
                completed += 1;
                if completed == 1 || completed % 100 == 0 {
                    info!(%day, completed, "summarized datafeed history");
                }
                // Yield between dates and check the ingestion backlog again.
                sleep(Duration::from_millis(10)).await;
                continue;
            }
            Ok(None) => {
                if completed != 0 {
                    info!(completed, "finished datafeed history batch");
                    completed = 0;
                }
            }
            Err(error) => warn!(
                ?error,
                "daily feed statistics failed, retrying in one minute"
            ),
        }
        sleep(Duration::from_secs(60)).await;
    }
}

async fn refresh_one(pool: &PgPool) -> Result<Option<NaiveDate>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    // Claim a single missing or invalidated date. The same row is locked
    // by late arrivals, so the following READ COMMITTED statement sees
    // every insert that won the race. Later inserts invalidate our result.
    let day: Option<NaiveDate> = sqlx::query_scalar(
        "INSERT INTO datafeed_daily_stats (day)
         SELECT day FROM datafeed_stat_dates
         LEFT JOIN datafeed_daily_stats s USING (day)
         WHERE day < (now() AT TIME ZONE 'UTC')::date
           AND (s.computed_at IS NULL OR s.gap_seconds <> $1)
           AND NOT EXISTS (SELECT FROM datafeed_queue)
           AND NOT EXISTS (SELECT FROM datafeed_ingestion WHERE enabled AND NOT ready)
         ORDER BY day LIMIT 1
         ON CONFLICT (day) DO UPDATE SET computed_at = NULL
         WHERE datafeed_daily_stats.computed_at IS NULL OR datafeed_daily_stats.gap_seconds <> $1
         RETURNING day",
    )
    .bind(COLLECTION_GAP_SECONDS)
    .fetch_optional(&mut *tx)
    .await?;

    if let Some(day) = day {
        sqlx::query(
            "UPDATE datafeed_daily_stats SET
                poll_count = s.poll_count, update_count = s.update_count,
                first_poll = s.first_poll, last_poll = s.last_poll,
                longest_interval = s.longest_interval, gaps = s.gaps,
                gap_seconds = $2, computed_at = clock_timestamp()
             FROM datafeed_summarize_day($1, $2) s WHERE day = $1",
        )
        .bind(day)
        .bind(COLLECTION_GAP_SECONDS)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(day)
}

#[cfg(test)]
mod tests;
