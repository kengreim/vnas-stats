use crate::{
    poll::{Outcome, Poll},
    spool::Pending,
};
use chrono::{DateTime, Utc};
use parking_lot::RwLock;
use serde::Serialize;
use std::sync::Arc;
use tracing::{info, warn};

#[derive(Default, Serialize)]
pub struct Status {
    checks: u64,
    snapshots: u64,
    repeats: u64,
    failures: u64,
    partial_checks: u64,
    last_complete: Option<DateTime<Utc>>,
    pub consecutive_failures: u32,
    pub pending: usize,
    pending_bytes: u64,
    last_check: Option<DateTime<Utc>>,
    last_success: Option<DateTime<Utc>>,
    last_upload: Option<DateTime<Utc>>,
    uploaded_through: Option<DateTime<Utc>>,
    latest_network_version: Option<DateTime<Utc>>,
    pub retrying: bool,
    #[serde(skip)]
    latest_digest: String,
    #[serde(skip)]
    stale: bool,
}

pub type Health = Arc<RwLock<Status>>;

impl Status {
    pub fn queued(&mut self, item: &Pending) {
        self.pending += 1;
        self.pending_bytes += item.size;
    }

    pub fn uploaded(&mut self, item: &Pending) {
        self.pending -= 1;
        self.pending_bytes -= item.size;
        self.last_upload = Some(Utc::now());
        self.uploaded_through = Some(item.started);
        self.retrying = false;
    }

    pub fn observe(&mut self, poll: &Poll) {
        let source = poll.source.name();
        self.last_check = Some(poll.received);
        self.checks += 1;
        let meta = match &poll.outcome {
            Outcome::Failure { error } => {
                self.failures += 1;
                self.consecutive_failures = self.consecutive_failures.saturating_add(1);
                warn!(source, error, status=?poll.status, retry_after=?poll.retry_after_seconds,
                    failures=self.consecutive_failures, "pilot poll failed");
                return;
            }
            Outcome::Snapshot { metadata, .. } => {
                self.snapshots += 1;
                metadata
            }
            Outcome::Repeat { metadata, .. } => {
                self.repeats += 1;
                metadata
            }
        };
        if self
            .last_success
            .is_some_and(|t| (poll.received - t).num_seconds() > 20)
        {
            warn!(source, previous=?self.last_success, current=%poll.received, "pilot capture gap");
        }
        if meta.rejected_rows > 0 {
            self.partial_checks += 1;
            warn!(
                source,
                rejected = meta.rejected_rows,
                kept = meta.rows,
                "partial pilot snapshot"
            );
        } else {
            self.last_complete = Some(poll.received);
        }
        self.last_success = Some(poll.received);
        self.consecutive_failures = 0;
        if let Some(version) = meta.version {
            if let Some(last) = self.latest_network_version {
                let delta = (version - last).num_milliseconds();
                if !(0..=22_500).contains(&delta)
                    || (delta == 0 && meta.digest != self.latest_digest)
                {
                    warn!(source, %version, previous=%last, delta_ms=delta, "pilot feed version anomaly");
                }
            }
            if self.latest_network_version.is_none_or(|t| version > t) {
                self.latest_network_version = Some(version);
                self.latest_digest.clone_from(&meta.digest);
            }
            let stale = (poll.received - version).num_seconds() > 90;
            if stale && !self.stale {
                warn!(source, %version, "pilot network feed stale");
            }
            self.stale = stale;
        }
        if self.checks % 6 == 1 {
            info!(source, rows=meta.rows, version=?meta.version, pending=self.pending,
                  pending_bytes=self.pending_bytes, snapshots=self.snapshots, repeats=self.repeats,
                  failures=self.failures, "pilot collector progress");
        }
    }

    pub fn healthy(&self, now: DateTime<Utc>) -> bool {
        let recent = |t: DateTime<Utc>| (now - t).num_seconds() < 65;
        !self.retrying
            && !self.stale
            && self.last_complete.is_some_and(recent)
            && self.uploaded_through.is_some_and(recent)
    }
}

pub async fn response(
    network: Health,
    transceivers: Health,
) -> (axum::http::StatusCode, axum::Json<serde_json::Value>) {
    use axum::http::StatusCode;
    let now = Utc::now();
    let network = network.read();
    let radios = transceivers.read();
    let ok = network.healthy(now) && radios.healthy(now);
    let code = if ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        code,
        axum::Json(serde_json::json!({
            "as_of": now, "healthy": ok,
            "network": *network, "transceivers": *radios,
        })),
    )
}
