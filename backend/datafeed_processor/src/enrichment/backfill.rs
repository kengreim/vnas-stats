//! Explicit one-shot command. Never claim ingestion or modify the queue.
//! Lock only closed, unenriched sessions. Their opening metadata and all
//! child intervals commit together, so the next invocation can safely resume.
use super::{Opening, Time, Timeline};
use crate::helpers::{ControllerCloseReason as Reason, login_times_match, parse_controller_parts};
use shared::vnas::datafeed::{Controller, DatafeedRoot};
use sqlx::{PgConnection, PgPool, types::Json};
use std::collections::HashMap;
use uuid::Uuid;

#[derive(sqlx::FromRow)]
struct Session {
    id: Uuid,
    cid: i32,
    login_time: Time,
    primary_position_id: String,
    start_time: Time,
    end_time: Time,
}

impl Session {
    fn matches(&self, c: &Controller) -> bool {
        c.is_active
            && login_times_match(&self.login_time, &c.login_time)
            && self.primary_position_id == c.primary_position_id
    }
}

#[derive(serde::Serialize)]
struct Metadata {
    id: Uuid,
    #[serde(flatten)]
    opening: serde_json::Value,
    close_reason: Option<&'static str>,
}

struct Replay {
    pending: std::collections::VecDeque<Session>,
    active: HashMap<i32, Session>,
    metadata: HashMap<Uuid, Metadata>,
    timeline: Timeline,
}

impl Replay {
    fn apply(&mut self, feed: DatafeedRoot, at: Time) -> Result<(), sqlx::Error> {
        let mut controllers = HashMap::new();
        for c in &feed.controllers {
            if let Ok(parts) = parse_controller_parts(c) {
                controllers.insert(parts.cid, c);
            }
        }
        // End the previous interval before opening a replacement at the same instant.
        for (cid, s) in self.active.extract_if(|_, s| s.end_time <= at) {
            if s.end_time != at {
                return Err(sqlx::Error::Protocol(format!(
                    "missing closing feed for {}",
                    s.id
                )));
            }
            let reason = match controllers.get(&cid) {
                None => Reason::MissingFromDatafeed,
                Some(c) if !c.is_active => Reason::DeactivatedPosition,
                Some(c) if !s.matches(c) => Reason::changed(&s.login_time, c),
                Some(_) => {
                    return Err(sqlx::Error::Protocol(format!(
                        "ambiguous close for {} at {at}",
                        s.id
                    )));
                }
            };
            self.metadata.get_mut(&s.id).unwrap().close_reason = Some(reason.as_str());
            self.timeline.close(s.id, at);
        }
        while self.pending.front().is_some_and(|s| s.start_time <= at) {
            let s = self.pending.pop_front().unwrap();
            let Some(c) = controllers
                .get(&s.cid)
                .filter(|c| s.start_time == at && s.matches(c))
            else {
                return Err(sqlx::Error::Protocol(format!(
                    "missing or mismatched opening for {} at {at}",
                    s.id
                )));
            };
            self.metadata.insert(
                s.id,
                Metadata {
                    id: s.id,
                    opening: serde_json::to_value(Opening::from(*c))
                        .map_err(|e| sqlx::Error::Encode(Box::new(e)))?,
                    close_reason: None,
                },
            );
            if self.active.insert(s.cid, s).is_some() {
                return Err(sqlx::Error::Protocol(format!(
                    "overlapping sessions at {at}"
                )));
            }
        }
        for s in self.active.values() {
            let Some(c) = controllers.get(&s.cid).filter(|c| s.matches(c)) else {
                return Err(sqlx::Error::Protocol(format!(
                    "archive disagrees with session {} at {at}",
                    s.id
                )));
            };
            self.timeline.observe(s.id, c, at);
        }
        Ok(())
    }
}

async fn replay(conn: &mut PgConnection, sessions: Vec<Session>) -> Result<(), sqlx::Error> {
    let start = sessions[0].start_time;
    let end = sessions.iter().map(|s| s.end_time).max().unwrap();
    let mut state = Replay {
        pending: sessions.into(),
        active: HashMap::new(),
        metadata: HashMap::new(),
        timeline: Timeline::default(),
    };
    let mut decoder = zstd::bulk::Decompressor::new().map_err(sqlx::Error::Io)?;
    let mut cursor = start;
    loop {
        let batch = sqlx::query_as::<_, (Time, Time, Vec<u8>, i32, String)>(
            "SELECT updated_at,created_at,payload_compressed,original_size_bytes,compression_algo
             FROM datafeed_payloads WHERE updated_at >= $1 AND updated_at <= $2
             ORDER BY updated_at LIMIT 256",
        )
        .bind(cursor)
        .bind(end)
        .fetch_all(&mut *conn)
        .await?;
        if batch.is_empty() {
            break;
        }
        for (at, captured, compressed, size, algo) in batch {
            if algo != "zstd" || size <= 0 {
                return Err(sqlx::Error::Protocol(format!(
                    "unsupported archive at {at}"
                )));
            }
            let raw = decoder
                .decompress(&compressed, size as usize)
                .map_err(sqlx::Error::Io)?;
            let feed: DatafeedRoot = serde_json::from_slice(&raw)
                .map_err(|_| sqlx::Error::Protocol(format!("invalid feed at {at}")))?;
            if feed.updated_at.timestamp_micros() != at.timestamp_micros() {
                return Err(sqlx::Error::Protocol(format!(
                    "archive timestamp mismatch at {at}"
                )));
            }
            cursor = at + chrono::Duration::microseconds(1);
            // Before the high-water check, stale empty versions could arrive
            // hours late. They cannot describe a split inside a recorded
            // session. Require positive evidence of out-of-order capture.
            if feed.controllers.is_empty()
                && !state.active.is_empty()
                && state.active.values().all(|s| s.end_time > at)
                && state.pending.front().is_none_or(|s| s.start_time > at)
                && sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS (SELECT FROM datafeed_payloads
                     WHERE updated_at > $1 AND updated_at <= $2 AND created_at < $3)",
                )
                .bind(at)
                .bind(end)
                .bind(captured)
                .fetch_one(&mut *conn)
                .await?
            {
                eprintln!("Skipped stale empty feed at {at}, captured at {captured}");
                continue;
            }
            state.apply(feed, at)?;
        }
        if cursor > end {
            break;
        }
    }
    if !state.pending.is_empty() || !state.active.is_empty() {
        return Err(sqlx::Error::Protocol(format!(
            "incomplete archive between {start} and {end}"
        )));
    }
    state.timeline.save(conn).await?;
    let metadata = state.metadata.into_values().collect::<Vec<_>>();
    let result = sqlx::query(
        "UPDATE controller_sessions s SET artcc_id=m.artcc_id,
            primary_facility_id=m.primary_facility_id,role=m.role,
            facility_type=m.facility_type,primary_frequency=m.primary_frequency,
            close_reason=coalesce(s.close_reason,m.close_reason)
         FROM jsonb_to_recordset($1) m(id uuid, artcc_id text,primary_facility_id text,
            role text,facility_type text,primary_frequency int,close_reason text)
         WHERE s.id=m.id AND s.artcc_id IS NULL AND s.end_time IS NOT NULL",
    )
    .bind(Json(&metadata))
    .execute(conn)
    .await?;
    if result.rows_affected() != metadata.len() as u64 {
        return Err(sqlx::Error::Protocol(
            "session count changed during replay".into(),
        ));
    }
    Ok(())
}

pub async fn run(pool: &PgPool) -> Result<(), sqlx::Error> {
    let mut count = 0;
    loop {
        let mut tx = pool.begin().await?;
        let sessions = sqlx::query_as::<_, Session>(
            "SELECT id,cid,login_time,primary_position_id,start_time,end_time
             FROM controller_sessions
             WHERE artcc_id IS NULL AND end_time IS NOT NULL
             ORDER BY start_time,id LIMIT 500 FOR UPDATE",
        )
        .fetch_all(&mut *tx)
        .await?;
        if sessions.is_empty() {
            let carry: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM controller_sessions WHERE artcc_id IS NULL AND end_time IS NULL"
            ).fetch_one(&mut *tx).await?;
            tx.commit().await?;
            println!(
                "Enriched {count} closed sessions. {carry} pre-rollout sessions are still open."
            );
            return Ok(());
        }
        let first = sessions[0].start_time;
        count += sessions.len();
        replay(&mut tx, sessions).await?;
        tx.commit().await?;
        println!("Committed batch starting {first}, {count} sessions this run");
    }
}
