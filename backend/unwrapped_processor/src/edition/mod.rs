//! First edition rules. Keep calculation and serialized schema versions independent.
mod activity;
mod rank;
mod staffing;

use activity::{Activity, summarize};
use anyhow::{Result, ensure};
use chrono::{DateTime, Utc};
use rank::{Comparisons, compare};
use serde::Serialize;
use staffing::{Crew, Peak};
use std::collections::BTreeMap;

pub const CALCULATION_VERSION: &str = "1.1";
pub const SCHEMA_VERSION: i32 = 2;
const ELIGIBLE_MICROS: i64 = 3_600_000_000;
type Timestamp = DateTime<Utc>;

fn seconds(micros: i64) -> f64 {
    micros as f64 / 1_000_000.0
}

#[derive(Debug, sqlx::FromRow)]
pub struct Session {
    pub cid: i32,
    pub position: String,
    pub callsign: String,
    pub artcc: Option<String>,
    pub artcc_name: Option<String>,
    pub observer: bool,
    pub atis: bool,
    pub carry_in: bool,
    pub start: Timestamp,
    pub stop: Timestamp,
}

impl Session {
    fn suffix(&self) -> &str {
        self.callsign
            .rsplit_once('_')
            .map_or("", |(_, suffix)| suffix)
    }

    fn micros(&self) -> i64 {
        self.stop.timestamp_micros() - self.start.timestamp_micros()
    }
    fn contains(&self, at: Timestamp) -> bool {
        self.start <= at && at < self.stop
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Controller {
    pub activity: Activity,
    pub first_callsign: String,
    pub first_at: Timestamp,
    pub already_online: bool,
    pub present_at_network_peak: bool,
    pub biggest_crew: Option<Crew>,
    pub comparisons: Comparisons,
    #[serde(skip)]
    micros: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Area {
    pub activity: Activity,
    pub controller_count: usize,
    pub staffed_seconds: f64,
    pub staffing_coverage_percent: f64,
    pub center_staffed_seconds: f64,
    pub center_coverage_percent: f64,
    pub peak: Peak,
    pub controllers_at_network_peak: usize,
    pub comparisons: Comparisons,
    #[serde(skip)]
    micros: i64,
    #[serde(skip)]
    staffed_micros: i64,
}

pub struct Scope {
    pub name: String,
    pub stats: Area,
    pub controllers: BTreeMap<i32, Controller>,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Quality {
    observer_rows: usize,
    atis_rows: usize,
    empty_rows: usize,
    overlap_rows: usize,
    unmapped_rows: usize,
    unmapped_seconds: f64,
    unmapped_at_network_peak: usize,
    eligible_for_network_percentiles: usize,
}

pub struct Report {
    pub network: Scope,
    pub artccs: BTreeMap<String, Scope>,
    pub mapping: BTreeMap<String, Option<String>>,
    pub quality: Quality,
}

// Input is ordered by original start time, then session ID. Preserve touching
// rows and reconnect gaps. Never arbitrarily assign overlapping time to a sector.
fn normalize(rows: Vec<Session>, quality: &mut Quality) -> Result<Vec<Session>> {
    let mut eligible: Vec<Session> = Vec::new();
    let mut previous = BTreeMap::<i32, usize>::new();
    for mut s in rows {
        quality.observer_rows += usize::from(s.observer);
        quality.atis_rows += usize::from(s.atis);
        if s.observer || s.atis {
            continue;
        }
        if s.stop <= s.start {
            quality.empty_rows += 1;
            continue;
        }
        if let Some(&idx) = previous.get(&s.cid) {
            let last = &eligible[idx];
            if s.start < last.stop {
                ensure!(
                    s.position == last.position && s.callsign == last.callsign,
                    "Conflicting simultaneous controller assignments at {}",
                    s.start
                );
                quality.overlap_rows += 1;
                s.start = last.stop;
                if s.stop <= s.start {
                    continue;
                }
            }
        }
        previous.insert(s.cid, eligible.len());
        eligible.push(s);
    }
    if quality.overlap_rows > 0 {
        eligible.sort_by_key(|s| s.start);
    }
    ensure!(
        !eligible.is_empty(),
        "No eligible controlling time in the reporting window"
    );
    Ok(eligible)
}

fn scope(
    rows: &[&Session],
    artcc: Option<&str>,
    network_peak: Option<Timestamp>,
    window_micros: i64,
) -> Scope {
    let mut staffing = staffing::measure(rows, artcc);
    let at = network_peak.unwrap_or(staffing.peak.at);
    let mut per_cid: BTreeMap<i32, Vec<&Session>> = BTreeMap::new();
    for &s in rows {
        per_cid.entry(s.cid).or_default().push(s);
    }
    let mut controllers: BTreeMap<_, _> = per_cid
        .into_iter()
        .map(|(cid, shifts)| {
            let first = shifts[0];
            (
                cid,
                Controller {
                    activity: summarize(&shifts),
                    first_at: first.start,
                    first_callsign: first.callsign.clone(),
                    already_online: first.carry_in,
                    present_at_network_peak: shifts.iter().any(|s| s.contains(at)),
                    biggest_crew: staffing.crews.remove(&cid),
                    comparisons: Comparisons::new(),
                    micros: shifts.iter().map(|s| s.micros()).sum(),
                },
            )
        })
        .collect();

    compare(
        "totalSeconds",
        controllers
            .values_mut()
            .filter(|c| c.micros >= ELIGIBLE_MICROS)
            .map(|c| (c.micros, &mut c.comparisons)),
        true,
    );
    if artcc.is_none() {
        compare(
            "activeDays",
            controllers
                .values_mut()
                .filter(|c| c.micros >= ELIGIBLE_MICROS)
                .map(|c| (c.activity.active_days as i64, &mut c.comparisons)),
            true,
        );
    }
    Scope {
        name: if artcc.is_some() {
            rows[0].artcc_name.clone().unwrap()
        } else {
            String::from("vNAS")
        },
        stats: Area {
            activity: summarize(rows),
            controller_count: controllers.len(),
            staffed_seconds: seconds(staffing.staffed_micros),
            staffing_coverage_percent: 100.0 * staffing.staffed_micros as f64
                / window_micros as f64,
            center_staffed_seconds: seconds(staffing.center_micros),
            center_coverage_percent: 100.0 * staffing.center_micros as f64 / window_micros as f64,
            peak: staffing.peak,
            controllers_at_network_peak: controllers
                .values()
                .filter(|c| c.present_at_network_peak)
                .count(),
            comparisons: Comparisons::new(),
            micros: controllers.values().map(|c| c.micros).sum(),
            staffed_micros: staffing.staffed_micros,
        },
        controllers,
    }
}

pub fn calculate(sessions: Vec<Session>, window: &crate::Window) -> Result<Report> {
    // Count all elapsed time, including quiet periods at either end of a preview.
    let window_micros = window.cutoff.timestamp_micros() - window.start.timestamp_micros();
    let mut quality = Quality::default();
    let sessions = normalize(sessions, &mut quality)?;
    let rows: Vec<_> = sessions.iter().collect();
    let mut network = scope(&rows, None, None, window_micros);
    let peak_at = network.stats.peak.at;
    quality.eligible_for_network_percentiles = network
        .controllers
        .values()
        .filter(|c| c.micros >= ELIGIBLE_MICROS)
        .count();

    let mut mapping = BTreeMap::new();
    let mut by_artcc: BTreeMap<&str, Vec<&Session>> = BTreeMap::new();
    let mut unmapped = 0;
    for s in rows {
        mapping
            .entry(s.position.clone())
            .or_insert_with(|| s.artcc.clone());
        if let Some(id) = &s.artcc {
            by_artcc.entry(id).or_default().push(s);
        } else {
            quality.unmapped_rows += 1;
            unmapped += s.micros();
            quality.unmapped_at_network_peak += usize::from(s.contains(peak_at));
        }
    }
    quality.unmapped_seconds = seconds(unmapped);
    let mut artccs = BTreeMap::new();
    for (id, local) in by_artcc {
        let area = scope(&local, Some(id), Some(peak_at), window_micros);
        for (cid, c) in &area.controllers {
            let best = &mut network.controllers.get_mut(cid).unwrap().biggest_crew;
            if let Some(crew) = &c.biggest_crew
                && best.as_ref().is_none_or(|old| crew.preferred_to(old))
            {
                *best = Some(crew.clone());
            }
        }
        artccs.insert(id.to_owned(), area);
    }
    let accounted = artccs.values().map(|s| s.stats.micros).sum::<i64>() + unmapped;
    let peak_count = artccs
        .values()
        .map(|s| s.stats.controllers_at_network_peak)
        .sum::<usize>()
        + quality.unmapped_at_network_peak;
    ensure!(
        accounted == network.stats.micros && peak_count == network.stats.peak.count,
        "Network and ARTCC figures do not reconcile"
    );
    compare(
        "totalSeconds",
        artccs
            .values_mut()
            .map(|s| (s.stats.micros, &mut s.stats.comparisons)),
        false,
    );
    compare(
        "staffedSeconds",
        artccs
            .values_mut()
            .map(|s| (s.stats.staffed_micros, &mut s.stats.comparisons)),
        false,
    );
    compare(
        "peakControllers",
        artccs
            .values_mut()
            .map(|s| (s.stats.peak.count as i64, &mut s.stats.comparisons)),
        false,
    );
    Ok(Report {
        network,
        artccs,
        mapping,
        quality,
    })
}

#[cfg(test)]
mod tests;
