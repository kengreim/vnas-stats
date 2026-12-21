//! Record detection immediately. Record the outcome in the same transaction
//! as the recovered polls, checkpoint and processor release.
use super::{GapLimits, archive::Window};
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Utc};
use sqlx::{PgConnection, Postgres, Transaction};
use tracing::{error, info, warn};
use uuid::Uuid;

pub(super) struct Recovery {
    pub id: Uuid,
    pub window: Window,
    pub limits: GapLimits,
}

pub(super) async fn begin(
    db: &mut PgConnection,
    lo: DateTime<Utc>,
    hi: DateTime<Utc>,
    limits: GapLimits,
) -> Result<Uuid> {
    let id = sqlx::query_scalar(
        "INSERT INTO datafeed_recoveries(id,gap_start,gap_end,trigger_seconds,critical_seconds)
         VALUES ($1,$2,$3,$4,$5)
         ON CONFLICT (gap_start,gap_end) DO UPDATE SET
            last_attempt_at=clock_timestamp(), attempts=datafeed_recoveries.attempts+1,
            trigger_seconds=excluded.trigger_seconds, critical_seconds=excluded.critical_seconds
         WHERE datafeed_recoveries.published_at IS NULL
         RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(lo)
    .bind(hi)
    .bind(limits.trigger.num_seconds())
    .bind(limits.critical.num_seconds())
    .fetch_optional(db)
    .await?
    .context("recovery already published for this window")?;
    Ok(id)
}

impl Recovery {
    pub async fn finish(&self, tx: &mut Transaction<'_, Postgres>) -> Result<()> {
        // Only R2 polls can be strictly inside two consecutive live polls.
        let severity = self.window.severity(self.limits);
        let count: i32 = sqlx::query_scalar(
            "UPDATE datafeed_recoveries r SET
             published_at=clock_timestamp(), backup_through=$2, severity=$3,
             largest_gap_us=$4, remaining_gaps=$5,
             recovered_poll_ids=ARRAY(SELECT id FROM staged
                 WHERE created_at>r.gap_start AND created_at<r.gap_end ORDER BY created_at,id)
             WHERE r.id=$1 AND published_at IS NULL RETURNING recovered_count",
        )
        .bind(self.id)
        .bind(self.window.backup_through)
        .bind(severity)
        .bind(
            self.window
                .largest
                .num_microseconds()
                .context("invalid gap duration")?,
        )
        .bind(sqlx::types::Json(&self.window.gaps))
        .fetch_one(&mut **tx)
        .await?;
        ensure!(
            usize::try_from(count)? == self.window.keys.len(),
            "unexpected recovery poll count"
        );
        if severity == "critical" {
            sqlx::query("SELECT pg_notify('datafeed_recovery_critical',$1)")
                .bind(self.id.to_string())
                .execute(&mut **tx)
                .await?;
        }
        Ok(())
    }

    pub fn report(&self) {
        let id = self.id;
        let recovered = self.window.keys.len();
        let largest_gap_ms = self.window.largest.num_milliseconds();
        match self.window.severity(self.limits) {
            "critical" => {
                error!(%id, recovered, largest_gap_ms, "critical datafeed gap accepted, processing resumed");
            }
            "warning" => {
                warn!(%id, recovered, largest_gap_ms, "incomplete datafeed coverage, processing resumed");
            }
            _ => info!(%id, recovered, largest_gap_ms, "datafeed recovery complete"),
        }
    }
}
