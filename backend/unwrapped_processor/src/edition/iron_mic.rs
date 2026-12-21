//! Iron Mic measures callsign uptime, independently of controller-hours.
use super::{Session, Timestamp};
use crate::Window;
use chrono::Months;
use serde::Serialize;
use shared::iron_mic::{CallsignDurationStatsRecord, standings};
use sqlx::PgConnection;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Serialize)]
struct Standing {
    rank: usize,
    category: &'static str,
    callsign: String,
    seconds: i64,
    artcc: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recap {
    completed_months: usize,
    // January first. The last entry may be an in-progress contest.
    months: Vec<Vec<Standing>>,
    annual: Vec<Standing>,
    // Keep existing winner lists first-place only for older readers.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    runners_up: Vec<Standing>,
}

impl Recap {
    pub fn for_artcc(&self, id: &str) -> Self {
        let local = |rows: &Vec<Standing>| {
            rows.iter()
                .filter(|row| row.artcc.as_deref() == Some(id))
                .cloned()
                .collect()
        };
        Self {
            completed_months: self.completed_months,
            months: self.months.iter().map(local).collect(),
            annual: local(&self.annual),
            runners_up: Vec::new(),
        }
    }
}

pub async fn load(
    db: &mut PgConnection,
    window: &Window,
    sessions: &[Session],
) -> Result<Recap, sqlx::Error> {
    let mut months = Vec::new();
    let mut start = window.start;
    let mut completed_months = 0;
    while start < window.cutoff {
        let next = start + Months::new(1);
        let end = next.min(window.cutoff);
        months.push(leaders(
            standings(&mut *db, start, end, window.cutoff, None).await?,
            sessions,
            start,
            end,
            1,
        ));
        completed_months += usize::from(next == end);
        start = next;
    }
    // Score the entire window directly. Monthly wins and rounded times do
    // not determine which callsign led for the year.
    let (annual, runners_up) = leaders(
        standings(db, window.start, window.cutoff, window.cutoff, None).await?,
        sessions,
        window.start,
        window.cutoff,
        3,
    )
    .into_iter()
    .partition(|row| row.rank == 1);
    Ok(Recap {
        completed_months,
        months,
        annual,
        runners_up,
    })
}

fn leaders(
    rows: Vec<CallsignDurationStatsRecord>,
    sessions: &[Session],
    start: Timestamp,
    end: Timestamp,
    max_rank: usize,
) -> Vec<Standing> {
    let mut groups = BTreeMap::new();
    let mut results = Vec::new();
    // The shared query orders by descending whole seconds. Preserve every tie.
    for row in rows {
        let category = match row.suffix.to_ascii_uppercase().as_str() {
            "GND" => "GND",
            "TWR" => "TWR",
            "APP" | "DEP" => "TRACON",
            "CTR" => "CTR",
            _ => continue,
        };
        let (seen, last, rank) = groups.entry(category).or_insert((0, 0, 0));
        *seen += 1;
        if *last != row.duration_seconds {
            *last = row.duration_seconds;
            *rank = *seen;
        }
        if row.duration_seconds <= 0 || *rank > max_rank {
            continue;
        }
        let callsign = format!("{}_{}", row.prefix, row.suffix);
        // A callsign prefix need not match the root facility. Only credit
        // a region when the positions worked in this period identify one.
        let roots: BTreeSet<_> = sessions
            .iter()
            .filter(|s| {
                !s.observer
                    && !s.atis
                    && s.start < end
                    && s.stop > start
                    && s.start < s.stop
                    && s.callsign == callsign
            })
            .filter_map(|s| s.artcc.as_ref())
            .collect();
        results.push(Standing {
            rank: *rank,
            category,
            callsign,
            seconds: row.duration_seconds,
            artcc: if roots.len() == 1 {
                roots.first().copied().cloned()
            } else {
                None
            },
        });
    }
    results
}
