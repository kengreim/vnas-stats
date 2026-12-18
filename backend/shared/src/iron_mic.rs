//! Scoring for both the live Iron Mic standings and historical recaps.
use chrono::{DateTime, Utc};

#[derive(sqlx::FromRow)]
pub struct CallsignDurationStatsRecord {
    pub prefix: String,
    pub suffix: String,
    pub duration_seconds: i64,
    pub is_active: bool,
}

/// Clip callsign sessions before summing, then round once per callsign.
/// Recaps need the complete field to find every category winner and tie.
pub async fn standings(
    db: impl sqlx::PgExecutor<'_>,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    now: DateTime<Utc>,
    limit: Option<i64>,
) -> Result<Vec<CallsignDurationStatsRecord>, sqlx::Error> {
    sqlx::query_as(
        r"
        SELECT
            prefix,
            suffix,
            SUM(
                EXTRACT(EPOCH FROM (
                    LEAST(COALESCE(end_time, $3), $2) - GREATEST(start_time, $1)
                ))
            )::BIGINT AS duration_seconds,
            BOOL_OR(end_time IS NULL) AS is_active
        FROM callsign_sessions
        WHERE start_time < $2
          AND (end_time IS NULL OR end_time > $1)
          AND (prefix, suffix) <> ('SJU', 'APP')
        GROUP BY prefix, suffix
        ORDER BY duration_seconds DESC, prefix, suffix
        LIMIT $4
        ",
    )
    .bind(start)
    .bind(end)
    .bind(now)
    .bind(limit)
    .fetch_all(db)
    .await
}
