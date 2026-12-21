//! First edition rules. Keep calculation and serialized schema versions independent.
mod activity;
pub mod iron_mic;
mod network;
mod rank;
mod records;
mod staffing;
mod superlatives;

use activity::{Activity, summarize};
use anyhow::{Result, ensure};
use chrono::{DateTime, Utc};
use rank::{Comparisons, compare};
use serde::Serialize;
use staffing::{Crew, Peak};
use std::collections::{BTreeMap, BTreeSet};

pub const CALCULATION_VERSION: &str = "1.6";
pub const SCHEMA_VERSION: i32 = 3;
const ELIGIBLE_MICROS: i64 = 3_600_000_000;
type Timestamp = DateTime<Utc>;

fn seconds(micros: i64) -> f64 {
    micros as f64 / 1_000_000.0
}

#[derive(Debug, sqlx::FromRow)]
pub struct Session {
    pub cid: i32,
    pub user_rating: String,
    pub position: String,
    pub callsign: String,
    pub artcc: Option<String>,
    pub facility: Option<String>,
    pub artcc_name: Option<String>,
    pub observer: bool,
    pub atis: bool,
    pub carry_in: bool,
    pub start: Timestamp,
    pub stop: Timestamp,
    // Retain the clipped source duration before removing duplicate time.
    #[sqlx(skip)]
    source_micros: i64,
}

impl Session {
    fn suffix(&self) -> &str {
        self.callsign
            .rsplit_once('_')
            .map_or("", |(_, suffix)| suffix)
    }

    fn is_center(&self) -> bool {
        self.suffix().eq_ignore_ascii_case("CTR")
    }

    fn category(&self) -> String {
        match self.suffix().to_ascii_uppercase().as_str() {
            "APP" | "DEP" => "TRACON".into(),
            "" => "OTHER".into(),
            other => other.into(),
        }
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
    pub last_callsign: String,
    pub last_at: Timestamp,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub personal_records: Option<superlatives::PersonalRecords>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leader_index: Option<usize>,
    pub longest_session_seconds: f64,
    pub coworker_count: usize,
    pub solo_seconds: f64,
    pub artcc_openings: usize,
    pub artcc_peaks_witnessed: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artcc_hours_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artcc_center_hours_percent: Option<f64>,
    #[serde(skip)]
    peers: BTreeSet<i32>,
    #[serde(skip)]
    solo_micros: i64,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub controller_time_percentiles: Option<rank::ControllerTimePercentiles>,
    pub staffed_seconds: f64,
    pub staffing_coverage_percent: f64,
    pub center_staffed_seconds: f64,
    pub center_coverage_percent: f64,
    pub coverage: records::Coverage,
    pub center_coverage: Option<records::Coverage>,
    pub hourly_profile: [activity::Hour; 24],
    pub most_controllers_in_day: records::DailyCount,
    pub busiest_day_controller_count: usize,
    pub records: records::Records,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iron_mic: Option<iron_mic::Recap>,
    pub highlights: superlatives::Highlights,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network: Option<network::Network>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclusive: Option<network::Exclusive>,
    pub peak: Peak,
    pub peak_breakdown: staffing::Breakdown,
    pub peak_timeline: staffing::Timeline,
    pub controllers_at_network_peak: usize,
    pub comparisons: Comparisons,
    #[serde(skip)]
    micros: i64,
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
        s.source_micros = s.micros();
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
    window: &crate::Window,
) -> Scope {
    let window_micros = window.cutoff.timestamp_micros() - window.start.timestamp_micros();
    let mut staffing = staffing::measure(rows, artcc, window);
    let at = network_peak.unwrap_or(staffing.peak.at);
    let activity = summarize(rows);
    let micros = rows.iter().map(|s| s.micros()).sum::<i64>();
    let mut per_cid: BTreeMap<i32, Vec<&Session>> = BTreeMap::new();
    for &s in rows {
        per_cid.entry(s.cid).or_default().push(s);
    }
    let mut controllers: BTreeMap<_, _> = per_cid
        .into_iter()
        .map(|(cid, shifts)| {
            let first = shifts[0];
            let last = shifts.last().unwrap();
            let personal = summarize(&shifts);
            let total = shifts.iter().map(|s| s.micros()).sum::<i64>();
            let center_percent = artcc
                .and_then(|_| activity.categories.get("CTR"))
                .map(|all| {
                    let center = personal.categories.get("CTR").map_or(0, |cat| cat.micros);
                    100.0 * center as f64 / all.micros as f64
                });
            let presence = staffing.participation.remove(&cid).unwrap_or_default();
            let witnessed = presence
                .crew
                .as_ref()
                .is_some_and(|crew| crew.matched_artcc_peak);
            (
                cid,
                Controller {
                    activity: personal,
                    first_at: first.start,
                    first_callsign: first.callsign.clone(),
                    already_online: first.carry_in,
                    last_at: last.stop,
                    last_callsign: last.callsign.clone(),
                    personal_records: None,
                    leader_index: None,
                    longest_session_seconds: seconds(
                        shifts.iter().map(|s| s.source_micros).max().unwrap(),
                    ),
                    coworker_count: presence.peers.len(),
                    peers: presence.peers,
                    solo_micros: presence.solo_micros,
                    solo_seconds: seconds(presence.solo_micros),
                    artcc_openings: presence.openings,
                    artcc_peaks_witnessed: usize::from(witnessed),
                    artcc_hours_percent: artcc.map(|_| 100.0 * total as f64 / micros as f64),
                    artcc_center_hours_percent: center_percent,
                    present_at_network_peak: shifts.iter().any(|s| s.contains(at)),
                    biggest_crew: presence.crew,
                    comparisons: Comparisons::new(),
                    micros: total,
                },
            )
        })
        .collect();
    let (most_controllers_in_day, busiest_day_controller_count) =
        records::daily_counts(controllers.values(), activity.busiest_day);
    let coverage = records::coverage(rows);
    let centers: Vec<_> = rows.iter().copied().filter(|s| s.is_center()).collect();
    let center_coverage = (!centers.is_empty()).then(|| records::coverage(&centers));
    let center_micros = center_coverage.as_ref().map_or(0, |c| c.micros);
    Scope {
        name: if artcc.is_some() {
            rows[0].artcc_name.clone().unwrap()
        } else {
            String::from("vNAS")
        },
        stats: Area {
            hourly_profile: activity::profile(window, &activity),
            activity,
            controller_count: controllers.len(),
            controller_time_percentiles: rank::controller_time_percentiles(&controllers, rows),
            staffed_seconds: seconds(coverage.micros),
            staffing_coverage_percent: 100.0 * coverage.micros as f64 / window_micros as f64,
            center_staffed_seconds: seconds(center_micros),
            center_coverage_percent: 100.0 * center_micros as f64 / window_micros as f64,
            coverage,
            center_coverage,
            most_controllers_in_day,
            busiest_day_controller_count,
            records: records::records(rows),
            iron_mic: None,
            highlights: superlatives::highlights(
                rows,
                &mut controllers,
                micros,
                staffing.peak_positions,
            ),
            network: staffing.network,
            exclusive: None,
            peak: staffing.peak,
            peak_breakdown: staffing.breakdown,
            peak_timeline: staffing.timeline,
            controllers_at_network_peak: controllers
                .values()
                .filter(|c| c.present_at_network_peak)
                .count(),
            comparisons: Comparisons::new(),
            micros,
        },
        controllers,
    }
}

fn rank_controllers(scope: &mut Scope) {
    type Score = fn(&Controller) -> i64;
    let metrics: [(&str, Score); 5] = [
        ("totalSeconds", |c| c.micros),
        ("activeDays", |c| c.activity.active_days as i64),
        ("positionCount", |c| c.activity.position_count as i64),
        ("longestActiveDayStreak", |c| {
            c.activity.longest_active_day_streak as i64
        }),
        ("coworkerCount", |c| c.coworker_count as i64),
    ];
    for (name, score) in metrics {
        compare(
            name,
            scope
                .controllers
                .values_mut()
                .filter(|c| c.micros >= ELIGIBLE_MICROS)
                .map(|c| (score(c), &mut c.comparisons)),
            true,
        );
    }
}

pub fn calculate(sessions: Vec<Session>, window: &crate::Window) -> Result<Report> {
    let mut quality = Quality::default();
    let sessions = normalize(sessions, &mut quality)?;
    let rows: Vec<_> = sessions.iter().collect();
    let mut network = scope(&rows, None, None, window);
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
    let breadth = network.stats.network.as_mut().unwrap();
    for (id, local) in by_artcc {
        let mut area = scope(&local, Some(id), Some(peak_at), window);
        area.stats.exclusive = Some(breadth.exclusive.remove(id).unwrap_or_default());
        rank_controllers(&mut area);
        for (cid, c) in &mut area.controllers {
            let person = network.controllers.get_mut(cid).unwrap();
            person.peers.append(&mut c.peers);
            person.coworker_count = person.peers.len();
            person.solo_micros += c.solo_micros;
            person.solo_seconds = seconds(person.solo_micros);
            person.artcc_openings += c.artcc_openings;
            person.artcc_peaks_witnessed += c.artcc_peaks_witnessed;
            let best = &mut person.biggest_crew;
            if let Some(crew) = &c.biggest_crew
                && best.as_ref().is_none_or(|old| crew.preferred_to(old))
            {
                *best = Some(crew.clone());
            }
        }
        artccs.insert(id.to_owned(), area);
    }
    superlatives::complete(&sessions, &mut network, &mut artccs, window);
    rank_controllers(&mut network);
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
            .map(|s| (s.stats.coverage.micros, &mut s.stats.comparisons)),
        false,
    );
    compare(
        "centerStaffedSeconds",
        artccs.values_mut().map(|s| {
            (
                s.stats.center_coverage.as_ref().map_or(0, |c| c.micros),
                &mut s.stats.comparisons,
            )
        }),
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
