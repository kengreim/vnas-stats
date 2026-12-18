//! The backup is a single ordered writer. Poll time, never updatedAt, names
//! an object. A later upload witnesses completion of all earlier uploads.
use super::GapLimits;
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, TimeDelta, Timelike, Utc};
use futures::TryStreamExt;
use object_store::{ObjectStore, path::Path};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use shared::vnas::datafeed::DatafeedRoot;
use std::io::Read;
use uuid::Uuid;

const MAX_BYTES: usize = 32 * 1024 * 1024;
const PREFIX: &str = "vnas-polls/v1";

#[derive(Serialize, Deserialize)]
pub(super) struct Poll {
    pub id: Uuid,
    pub captured: DateTime<Utc>,
    pub payload: Value,
}

impl Poll {
    pub fn validate(&self) -> Result<DateTime<Utc>> {
        let feed = DatafeedRoot::deserialize(&self.payload).context("invalid vNAS datafeed")?;
        Ok(feed.updated_at)
    }

    pub fn filename(&self) -> String {
        format!("{}-{}.json.zst", self.captured.timestamp_micros(), self.id)
    }

    pub fn key(&self) -> Path {
        Path::from(format!("{}/{}", hour(self.captured), self.filename()))
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let bytes = serde_json::to_vec(self)?;
        ensure!(bytes.len() <= MAX_BYTES, "poll too large");
        Ok(zstd::encode_all(bytes.as_slice(), 3)?)
    }

    pub fn decode(bytes: &[u8], filename: &str) -> Result<Self> {
        let mut data = Vec::new();
        zstd::Decoder::new(bytes)?
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut data)?;
        ensure!(data.len() <= MAX_BYTES, "poll too large");
        let poll: Self = serde_json::from_slice(&data)?;
        ensure!(poll.filename() == filename, "poll identity mismatch");
        poll.validate()?;
        Ok(poll)
    }
}

fn hour(at: DateTime<Utc>) -> Path {
    Path::from(format!("{PREFIX}/{}", at.format("%Y/%m/%d/%H")))
}

fn timestamp(path: &Path) -> Result<DateTime<Utc>> {
    let (micros, id) = path
        .filename()
        .and_then(|s| s.split_once('-'))
        .context("unexpected backup key")?;
    let at = DateTime::from_timestamp_micros(micros.parse()?).context("invalid poll time")?;
    Uuid::parse_str(
        id.strip_suffix(".json.zst")
            .context("invalid poll suffix")?,
    )?;
    ensure!(path.prefix_matches(&hour(at)), "poll under wrong hour");
    Ok(at)
}

async fn list(store: &dyn ObjectStore, at: DateTime<Utc>) -> Result<Vec<(DateTime<Utc>, Path)>> {
    let mut objects = store.list(Some(&hour(at)));
    let mut result = Vec::new();
    while let Some(meta) = objects.try_next().await? {
        ensure!(meta.size <= MAX_BYTES as u64, "oversized backup object");
        result.push((timestamp(&meta.location)?, meta.location));
    }
    Ok(result)
}

/// First observe the uploader crossing the boundary, then list the window.
/// Listing in the opposite order can miss concurrent uploads at an hour change.
pub(super) async fn window(
    store: &dyn ObjectStore,
    lo: DateTime<Utc>,
    hi: DateTime<Utc>,
    limits: GapLimits,
) -> Result<Vec<Path>> {
    let mut witnessed = false;
    for at in [hi, hi + TimeDelta::hours(1)] {
        if list(store, at).await?.iter().any(|(t, _)| *t >= hi) {
            witnessed = true;
            break;
        }
    }
    ensure!(witnessed, "waiting for backup uploader to cross {hi}");
    let mut objects = Vec::new();
    let mut cursor = lo
        .with_minute(0)
        .unwrap()
        .with_second(0)
        .unwrap()
        .with_nanosecond(0)
        .unwrap();
    while cursor < hi {
        objects.extend(
            list(store, cursor)
                .await?
                .into_iter()
                .filter(|(t, _)| *t > lo && *t < hi),
        );
        cursor += TimeDelta::hours(1);
    }
    objects.sort_unstable();
    // Include the intervals from/to the two live polls even if R2 had
    // no intervening polls. Only the largest remaining gap blocks release.
    let mut previous = lo;
    let mut largest = (lo, lo);
    for at in objects.iter().map(|(t, _)| *t).chain([hi]) {
        if at - previous > largest.1 - largest.0 {
            largest = (previous, at);
        }
        previous = at;
    }
    let (start, end) = largest;
    let remaining = end - start;
    ensure!(
        remaining <= limits.critical,
        "critical gap in backup coverage from {start} to {end} exceeds {} seconds",
        limits.critical.num_seconds()
    );
    if remaining > limits.trigger {
        tracing::warn!(%start, %end, gap_ms = remaining.num_milliseconds(),
            "incomplete backup coverage within tolerance, continuing recovery");
    }
    Ok(objects.into_iter().map(|(_, key)| key).collect())
}

pub(super) async fn get(store: &dyn ObjectStore, key: Path) -> Result<Poll> {
    let bytes = store.get(&key).await?.bytes().await?;
    let poll = Poll::decode(&bytes, key.filename().context("missing filename")?)?;
    ensure!(poll.key() == key, "unexpected backup key");
    Ok(poll)
}
