//! Use a dedicated session for both the ownership lock and temporary staging.
//! Neither survives a lost connection. Only `publish()` changes the public queue.
use super::{
    GapLimits, Spool,
    archive::{self, Poll},
    audit::{self, Recovery},
};
use anyhow::{Result, ensure};
use chrono::{DateTime, Utc};
use futures::{StreamExt, TryStreamExt, stream};
use object_store::ObjectStore;
use shared::ingestion;
use sqlx::{Connection, PgConnection};
use tracing::info;

pub(super) struct Primary {
    db: PgConnection,
    last: Option<DateTime<Utc>>,
}

impl Primary {
    pub async fn connect(url: &str) -> Result<Self> {
        Self::claim(PgConnection::connect(url).await?).await
    }

    pub(super) async fn claim(mut db: PgConnection) -> Result<Self> {
        ensure!(
            ingestion::claim(&mut db).await?,
            "another primary owns ingestion"
        );
        let last = sqlx::query_scalar("SELECT last_poll FROM datafeed_ingestion")
            .fetch_one(&mut db)
            .await?;
        sqlx::query("CREATE TEMP TABLE staged (LIKE public.datafeed_queue INCLUDING INDEXES)")
            .execute(&mut db)
            .await?;
        info!(?last, "primary claimed, waiting for live poll");
        Ok(Self { db, last })
    }

    async fn stage(&mut self, poll: Poll) -> Result<()> {
        let updated = poll.validate()?;
        sqlx::query("INSERT INTO staged(id,created_at,updated_at,payload) VALUES ($1,$2,$3,$4)")
            .bind(poll.id)
            .bind(poll.captured)
            .bind(updated)
            .bind(poll.payload)
            .execute(&mut self.db)
            .await?;
        Ok(())
    }

    async fn recover(
        &mut self,
        store: &dyn ObjectStore,
        lo: DateTime<Utc>,
        hi: DateTime<Utc>,
        limits: GapLimits,
    ) -> Result<Recovery> {
        // Wait for any running batch before touching R2. A failed list,
        // witness or download leaves this gate closed across retries.
        sqlx::query("UPDATE datafeed_ingestion SET ready=false")
            .execute(&mut self.db)
            .await?;
        let id = audit::begin(&mut self.db, lo, hi, limits).await?;
        info!(%id, %lo, %hi, "recovering missing polls from R2");
        let window = archive::window(store, lo, hi, limits).await?;
        {
            let mut downloads = stream::iter(window.keys.iter().cloned())
                .map(|key| archive::get(store, key))
                .buffered(6);
            while let Some(poll) = downloads.try_next().await? {
                self.stage(poll).await?;
            }
        }
        Ok(Recovery { id, window, limits })
    }

    async fn publish(&mut self, through: DateTime<Utc>, recoveries: &[Recovery]) -> Result<()> {
        let mut tx = self.db.begin().await?;
        let (enabled, _) = ingestion::lock(&mut tx).await?;
        ensure!(enabled, "ingestion was disabled");
        let stale: bool = sqlx::query_scalar("SELECT EXISTS (
            SELECT FROM staged s WHERE s.updated_at < (SELECT max(updated_at) FROM datafeed_payloads)
            AND NOT EXISTS (SELECT FROM datafeed_payloads p WHERE p.updated_at=s.updated_at))")
            .fetch_one(&mut *tx).await?;
        ensure!(!stale, "unseen feed version predates processed history");
        let conflict: bool = sqlx::query_scalar(
            "SELECT EXISTS (
            SELECT updated_at FROM (
                SELECT updated_at,payload FROM staged
                UNION ALL SELECT q.updated_at,q.payload FROM datafeed_queue q
                WHERE EXISTS (SELECT FROM staged s WHERE s.updated_at=q.updated_at)
            ) v GROUP BY updated_at HAVING count(DISTINCT payload)>1)",
        )
        .fetch_one(&mut *tx)
        .await?;
        ensure!(!conflict, "conflicting payloads for the same feed version");
        let added = sqlx::query(
            "INSERT INTO datafeed_queue(id,updated_at,payload,created_at)
            SELECT id,updated_at,payload,created_at FROM staged ORDER BY updated_at,created_at,id",
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        for recovery in recoveries {
            recovery.finish(&mut tx).await?;
        }
        sqlx::query("UPDATE datafeed_ingestion SET ready=true,last_poll=$1")
            .bind(through)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM staged").execute(&mut *tx).await?;
        sqlx::query("NOTIFY datafeed_queue")
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        self.last = Some(through);
        for recovery in recoveries {
            recovery.report();
        }
        info!(added, %through, "published datafeed polls");
        Ok(())
    }

    /// On *any* error the caller drops the session. Polls appended during R2
    /// downloads join the same transaction. A new poll after the final scan
    /// belongs to the next batch, always strictly after the committed boundary.
    pub async fn drain(
        &mut self,
        spool: &Spool,
        store: &dyn ObjectStore,
        limits: GapLimits,
    ) -> Result<bool> {
        let mut cursor = self.last;
        let mut consumed = Vec::new();
        let mut recoveries = Vec::new();
        loop {
            let files = spool.files().await?;
            let mut staged = false;
            for file in files {
                if consumed.last().is_some_and(|last| &file <= last) {
                    continue;
                }
                let (_, poll) = spool.read(&file).await?;
                if self.last.is_some_and(|t| poll.captured <= t) {
                    // A lost COMMIT response can leave files on disk. Check the
                    // original ID before cleanup so clock rollback or a stale
                    // volume cannot silently discard an unacknowledged poll.
                    let committed: bool = sqlx::query_scalar(
                        "SELECT EXISTS (SELECT FROM datafeed_queue WHERE id=$1 AND created_at=$2)
                             OR EXISTS (SELECT FROM datafeed_messages WHERE queue_id=$1 AND enqueued_at=$2)")
                        .bind(poll.id).bind(poll.captured).fetch_one(&mut self.db).await?;
                    ensure!(
                        committed,
                        "unknown local poll predates checkpoint, check clock and spool"
                    );
                    spool.remove(&file).await?;
                    continue;
                }
                if let Some(lo) = cursor {
                    ensure!(poll.captured > lo, "non-monotonic capture clock");
                    if poll.captured - lo > limits.trigger {
                        recoveries.push(self.recover(store, lo, poll.captured, limits).await?);
                    }
                }
                cursor = Some(poll.captured);
                self.stage(poll).await?;
                consumed.push(file);
                staged = true;
            }
            if !staged {
                break;
            }
        }
        if let Some(through) = cursor.filter(|_| !consumed.is_empty()) {
            self.publish(through, &recoveries).await?;
            for file in consumed {
                spool.remove(&file).await?;
            }
            return Ok(true);
        }
        Ok(false)
    }
}
