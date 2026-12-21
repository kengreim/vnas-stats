use chrono::{DateTime, Utc};
use sqlx::{Pool, Postgres};

use shared::iron_mic::{self, CallsignDurationStatsRecord};

#[derive(Debug, thiserror::Error)]
pub enum QueryError {
    #[error(transparent)]
    Sql(#[from] sqlx::Error),
    #[error("illegal args for query: {0}")]
    IllegalArgs(String),
}

pub async fn get_iron_mic_stats(
    pool: &Pool<Postgres>,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    now: DateTime<Utc>,
    by_category: bool,
) -> Result<Vec<CallsignDurationStatsRecord>, QueryError> {
    if end <= start {
        return Err(QueryError::IllegalArgs(format!(
            "end must be greater than start. end = {end:?}. start = {start:?}"
        )));
    }

    // Preserve the original global top 150 for existing API clients.
    let limit = (!by_category).then_some(150);
    let mut rows = iron_mic::standings(pool, start, end, now, limit).await?;
    if by_category {
        // The shared query already sorts by duration, prefix and suffix.
        let mut counts = [0; 4];
        rows.retain(|row| {
            let group = match row.suffix.to_ascii_uppercase().as_str() {
                "GND" => 0,
                "TWR" => 1,
                "APP" | "DEP" => 2,
                "CTR" => 3,
                _ => return false,
            };
            counts[group] += 1;
            counts[group] <= 25
        });
    }
    Ok(rows)
}

// Use the same half-open UTC windows as the standings, including sessions
// that started in a previous month. Skip empty months and future dates.
pub async fn get_iron_mic_months(pool: &Pool<Postgres>) -> Result<Vec<String>, QueryError> {
    Ok(sqlx::query_scalar(
        r"
        SELECT to_char(m, 'YYYY-MM')
        FROM generate_series(
            (SELECT date_trunc('month', min(start_time) AT TIME ZONE 'UTC') FROM callsign_sessions),
            now() AT TIME ZONE 'UTC', interval '1 month'
        ) AS months(m)
        WHERE EXISTS (
            SELECT FROM callsign_sessions
            WHERE start_time < ((m + interval '1 month') AT TIME ZONE 'UTC')
              AND start_time < now()
              AND (end_time IS NULL OR end_time > (m AT TIME ZONE 'UTC'))
              AND upper(suffix) IN ('GND','TWR','APP','DEP','CTR')
              AND (prefix, suffix) <> ('SJU', 'APP')
        )
        ORDER BY m DESC
        ",
    )
    .fetch_all(pool)
    .await?)
}

pub async fn get_latest_datafeed_updated_at(
    pool: &Pool<Postgres>,
) -> Result<Option<DateTime<Utc>>, QueryError> {
    sqlx::query_scalar::<_, Option<DateTime<Utc>>>(
        r"
        SELECT max(updated_at)
        FROM datafeed_payloads
        ",
    )
    .fetch_one(pool)
    .await
    .map_err(QueryError::Sql)
}

#[derive(sqlx::FromRow)]
pub struct ActivitySnapshot {
    pub observed_at: DateTime<Utc>,
    pub active_controllers: i32,
    pub active_callsigns: i32,
    pub active_positions: i32,
}

/// Return activity snapshots between start/end, collapsing consecutive duplicates across any of the three counts.
pub async fn get_activity_snapshots(
    pool: &Pool<Postgres>,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<Vec<ActivitySnapshot>, QueryError> {
    if end <= start {
        return Err(QueryError::IllegalArgs(format!(
            "end must be greater than start. end = {end:?}. start = {start:?}"
        )));
    }

    sqlx::query_as::<_, ActivitySnapshot>(
        r#"
        SELECT observed_at, active_controllers, active_callsigns, active_positions
        FROM (
            SELECT
                observed_at,
                active_controllers,
                active_callsigns,
                active_positions,
                LAG(active_controllers) OVER (ORDER BY observed_at) AS prev_c,
                LAG(active_callsigns) OVER (ORDER BY observed_at) AS prev_cs,
                LAG(active_positions) OVER (ORDER BY observed_at) AS prev_p
            FROM session_activity_stats
            WHERE observed_at >= $1 AND observed_at <= $2
            ORDER BY observed_at
        ) s
        WHERE prev_c IS NULL
           OR active_controllers <> prev_c
           OR active_callsigns <> prev_cs
           OR active_positions <> prev_p
        ORDER BY observed_at
        "#,
    )
    .bind(start)
    .bind(end)
    .fetch_all(pool)
    .await
    .map_err(QueryError::Sql)
}
