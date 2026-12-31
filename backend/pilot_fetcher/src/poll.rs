//! Each successful check is either a full observation or a direct reference
//! to an earlier full observation. Never follow a chain across midnight.
use crate::feed::{self, Snapshot, Source};
use chrono::{DateTime, Utc};
use reqwest::{Client, Response, header};
use serde::Serialize;
use std::time::{Duration, SystemTime};
use uuid::Uuid;

const MAX_BODY: usize = 32 * 1024 * 1024;

#[derive(Clone)]
pub struct Anchor {
    pub key: String,
    pub metadata: Metadata,
    pub started: DateTime<Utc>,
}

#[derive(Clone, Serialize)]
pub struct Metadata {
    pub version: Option<DateTime<Utc>>,
    pub rows: usize,
    pub rejected_rows: usize,
    pub digest: String,
    pub last_modified: Option<String>,
}

#[derive(Serialize)]
pub struct Poll {
    pub schema: u8,
    pub source: Source,
    pub id: Uuid,
    pub started: DateTime<Utc>,
    pub received: DateTime<Utc>,
    pub status: Option<u16>,
    pub retry_after_seconds: Option<u64>,
    pub cache_age_seconds: Option<u64>,
    #[serde(flatten)]
    pub outcome: Outcome,
}

#[derive(Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Outcome {
    Snapshot {
        metadata: Metadata,
        data: serde_json::Value,
    },
    Repeat {
        metadata: Metadata,
        snapshot_key: String,
    },
    Failure {
        error: &'static str,
    },
}

impl Poll {
    pub fn anchor(&self, key: String) -> Option<Anchor> {
        match &self.outcome {
            Outcome::Snapshot { metadata, .. } => Some(Anchor {
                key,
                metadata: metadata.clone(),
                started: self.started,
            }),
            _ => None,
        }
    }
}

pub fn retry_after(value: &str, now: SystemTime) -> Option<u64> {
    value.trim().parse().ok().or_else(|| {
        httpdate::parse_http_date(value).ok().map(|when| {
            when.duration_since(now)
                .unwrap_or_default()
                .as_secs()
                .saturating_add(1)
        })
    })
}

async fn read_body(mut response: Response) -> Result<Vec<u8>, &'static str> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "body_read")? {
        if bytes.len() + chunk.len() > MAX_BODY {
            return Err("too_large");
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn observation(
    snapshot: Snapshot,
    last_modified: Option<String>,
    anchor: Option<&Anchor>,
) -> Outcome {
    let metadata = Metadata {
        version: snapshot.version,
        rows: snapshot.rows,
        rejected_rows: snapshot.rejected_rows,
        digest: snapshot.digest,
        last_modified,
    };
    if let Some(previous) = anchor.filter(|a| {
        a.metadata.digest == metadata.digest && a.metadata.rejected_rows == metadata.rejected_rows
    }) {
        return Outcome::Repeat {
            metadata,
            snapshot_key: previous.key.clone(),
        };
    }
    Outcome::Snapshot {
        metadata,
        data: snapshot.data,
    }
}

async fn request(
    client: &Client,
    url: &str,
    poll: &mut Poll,
    anchor: Option<&Anchor>,
) -> Result<Outcome, &'static str> {
    // Periodically force a full read even if a cache validator gets stuck.
    let conditional = anchor
        .filter(|a| (poll.started - a.started).num_seconds() < 45)
        .filter(|a| a.metadata.last_modified.is_some());
    let mut req = client.get(url);
    if let Some(modified) = conditional.and_then(|a| a.metadata.last_modified.as_ref()) {
        req = req.header(header::IF_MODIFIED_SINCE, modified);
    }
    let response = req.send().await.map_err(|e| {
        if e.is_timeout() {
            "timeout"
        } else {
            "transport"
        }
    })?;
    let status = response.status().as_u16();
    poll.status = Some(status);
    let headers = response.headers();
    poll.cache_age_seconds = headers
        .get(header::AGE)
        .and_then(|v| v.to_str().ok()?.parse().ok());
    poll.retry_after_seconds = headers
        .get(header::RETRY_AFTER)
        .and_then(|v| retry_after(v.to_str().ok()?, SystemTime::now()));
    if status == 304 {
        let a = conditional.ok_or("unexpected_304")?;
        return Ok(Outcome::Repeat {
            metadata: a.metadata.clone(),
            snapshot_key: a.key.clone(),
        });
    }
    if status != 200 {
        return Err("http_status");
    }
    let modified = headers.get(header::LAST_MODIFIED).and_then(|v| {
        let text = v.to_str().ok()?;
        httpdate::parse_http_date(text).ok()?;
        Some(text.to_owned())
    });
    let bytes = read_body(response).await?;
    poll.received = Utc::now();
    let source = poll.source;
    let snapshot = tokio::task::spawn_blocking(move || feed::project(source, &bytes))
        .await
        .map_err(|_| "projection_failed")??;
    Ok(observation(snapshot, modified, anchor))
}

pub async fn fetch(client: &Client, source: Source, url: &str, previous: Option<&Anchor>) -> Poll {
    let started = Utc::now();
    let mut poll = Poll {
        schema: 1,
        source,
        id: Uuid::now_v7(),
        started,
        received: started,
        status: None,
        retry_after_seconds: None,
        cache_age_seconds: None,
        outcome: Outcome::Failure {
            error: "incomplete",
        },
    };
    let anchor = previous.filter(|a| a.started.date_naive() == started.date_naive());
    poll.outcome = request(client, url, &mut poll, anchor)
        .await
        .unwrap_or_else(|error| Outcome::Failure { error });
    if poll.received == started {
        poll.received = Utc::now();
    }
    poll
}

/// No catch-up bursts. A success runs on a start-to-start clock. A failure
/// backs off from receipt and the server's Retry-After takes precedence.
pub fn delay(period: Duration, elapsed: Duration, failures: u32, poll: &Poll) -> Duration {
    if failures == 0 {
        return period.saturating_sub(elapsed);
    }
    let floor = if poll.status == Some(429) { 60 } else { 5 };
    let backoff = (floor << (failures - 1).min(6)).min(300);
    period.saturating_sub(elapsed).max(Duration::from_secs(
        backoff.max(poll.retry_after_seconds.unwrap_or_default().min(86_400)),
    ))
}
