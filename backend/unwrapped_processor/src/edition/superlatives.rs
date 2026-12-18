//! Public rows deliberately contain no controller identifiers or session dates.
//! Only the owner's report gets the join between a session and both its ranks.
use super::{Controller, ELIGIBLE_MICROS, Scope, Session, Timestamp, records::Run, seconds};
use chrono::{NaiveDate, TimeDelta};
use serde::Serialize;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, HashMap},
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Leader {
    pub rank: usize,
    pub seconds: f64,
    pub active_days: usize,
    pub favorite: String,
}

#[derive(Serialize)]
pub struct SessionLeader {
    pub rank: usize,
    pub callsign: String,
    pub seconds: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Highlights {
    pub leaders: Vec<Leader>,
    pub top_ten_percent: Option<f64>,
    pub sessions: BTreeMap<String, Vec<SessionLeader>>,
    pub peak_positions: usize,
    pub most_contributors: Run,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub rank: usize,
    pub group_size: usize,
    pub tie_count: usize,
    pub percentile: Option<usize>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalSession {
    pub start: Timestamp,
    pub callsign: String,
    pub artcc: Option<String>,
    pub category: String,
    pub seconds: f64,
    pub network: Place,
    pub local: Option<Place>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalRecords {
    pub sessions: Vec<PersonalSession>,
    pub top_five_count: usize,
    pub week_start: NaiveDate,
    pub week_end: NaiveDate,
    pub week_seconds: f64,
    pub versatile_day: NaiveDate,
    pub versatile_positions: usize,
    pub facility_count: usize,
    pub airport_count: usize,
    pub frequent_collaborators: usize,
}

// Coverage can span multiple callsigns, positions and handoffs. On equal
// contributor counts retain the earliest run, even if another lasted longer.
fn most_contributors(rows: &[&Session]) -> Run {
    let mut best: Option<Run> = None;
    let mut rest = rows;
    while let Some(first) = rest.first() {
        let mut end = first.stop;
        let mut controllers = BTreeSet::new();
        let mut areas = BTreeSet::new();
        while let Some(s) = rest.first() {
            if s.start > end {
                break;
            }
            end = end.max(s.stop);
            controllers.insert(s.cid);
            if let Some(id) = &s.artcc {
                areas.insert(id);
            }
            rest = &rest[1..];
        }
        if best
            .as_ref()
            .is_none_or(|b| b.controller_count < controllers.len())
        {
            best = Some(Run {
                start: first.start,
                end,
                seconds: seconds(end.timestamp_micros() - first.start.timestamp_micros()),
                controller_count: controllers.len(),
                artcc_count: areas.len(),
            });
        }
    }
    best.unwrap()
}

pub fn highlights(
    rows: &[&Session],
    controllers: &mut BTreeMap<i32, Controller>,
    total: i64,
    peak_positions: usize,
) -> Highlights {
    let mut eligible: Vec<_> = controllers
        .values_mut()
        .filter(|c| c.micros >= ELIGIBLE_MICROS)
        .collect();
    eligible.sort_by_key(|c| Reverse(c.micros));
    let mut leaders = Vec::new();
    let mut top_ten_percent = None;
    if eligible.len() >= 10 {
        let sum: i64 = eligible.iter().take(10).map(|c| c.micros).sum();
        top_ten_percent = Some(100. * sum as f64 / total as f64);
        let mut rank = 1;
        let mut prev = 0;
        for (i, c) in eligible.into_iter().take(10).enumerate() {
            if c.micros != prev {
                rank = i + 1;
            }
            prev = c.micros;
            c.leader_index = Some(i);
            leaders.push(Leader {
                rank,
                seconds: seconds(c.micros),
                active_days: c.activity.active_days,
                favorite: c.activity.top_callsigns[0].callsign.clone(),
            });
        }
    }
    Highlights {
        leaders,
        top_ten_percent,
        sessions: BTreeMap::new(),
        peak_positions,
        most_contributors: most_contributors(rows),
    }
}

type Ranks = BTreeMap<(i32, Timestamp), Place>;

fn rank_sessions(rows: &[&Session], scope: &mut Scope, ranks: &mut Ranks) {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for &s in rows {
        groups.entry(s.category()).or_default().push(s);
    }
    for (category, mut sessions) in groups {
        sessions.sort_by_key(|s| Reverse(s.source_micros));
        let n = sessions.len();
        let public = matches!(category.as_str(), "DEL" | "GND" | "TWR" | "TRACON" | "CTR")
            && sessions
                .iter()
                .map(|s| s.cid)
                .collect::<BTreeSet<_>>()
                .len()
                >= 5;
        let mut leaders = Vec::new();
        let mut higher = 0;
        for tied in sessions.chunk_by(|a, b| a.source_micros == b.source_micros) {
            let lower = n - higher - tied.len();
            let place = Place {
                rank: higher + 1,
                group_size: n,
                tie_count: tied.len(),
                percentile: (n >= 10 && tied.len() < n).then(|| 100 * lower / (n - 1)),
            };
            for s in tied {
                ranks.insert((s.cid, s.start), place);
                if public && leaders.len() < 5 {
                    leaders.push(SessionLeader {
                        rank: place.rank,
                        callsign: s.callsign.clone(),
                        seconds: seconds(s.source_micros),
                    });
                }
            }
            higher += tied.len();
        }
        if public {
            scope.stats.highlights.sessions.insert(category, leaders);
        }
    }
}

// Sessions are ordered by start. Count each pair on each UTC date once,
// even if they meet across several reconnects or in more than one ARTCC.
fn frequent(rows: &[Session]) -> BTreeMap<i32, usize> {
    let mut active: HashMap<&str, Vec<&Session>> = HashMap::new();
    let mut pairs = HashMap::new();
    let mut result = BTreeMap::new();
    for s in rows {
        let Some(area) = &s.artcc else { continue };
        let local = active.entry(area).or_default();
        local.retain(|p| p.stop > s.start);
        for p in local.iter() {
            let key = (s.cid.min(p.cid), s.cid.max(p.cid));
            let (last, count) = pairs.entry(key).or_insert((None, 0));
            let mut day = s.start.date_naive();
            let stop = p.stop.min(s.stop);
            while day.and_hms_opt(0, 0, 0).unwrap().and_utc() < stop && *count < 10 {
                if *last != Some(day) {
                    *last = Some(day);
                    *count += 1;
                    if *count == 10 {
                        *result.entry(s.cid).or_default() += 1;
                        *result.entry(p.cid).or_default() += 1;
                    }
                }
                day = day.succ_opt().unwrap();
            }
        }
        local.push(s);
    }
    result
}

fn personal(
    mut rows: Vec<&Session>,
    network: &Ranks,
    local: &Ranks,
    frequent_collaborators: usize,
    window: &crate::Window,
) -> PersonalRecords {
    let mut facilities = BTreeSet::new();
    let mut airports = BTreeSet::new();
    let mut days = BTreeMap::<_, (i64, BTreeSet<_>)>::new();
    let mut top_five_count = 0;
    for s in &rows {
        if let Some(id) = &s.facility {
            facilities.insert(id);
            if matches!(s.category().as_str(), "DEL" | "GND" | "TWR" | "RMP") {
                airports.insert(id);
            }
        }
        let mut cursor = s.start;
        while cursor < s.stop {
            let date = cursor.date_naive();
            let stop = s.stop.min(
                date.succ_opt()
                    .unwrap()
                    .and_hms_opt(0, 0, 0)
                    .unwrap()
                    .and_utc(),
            );
            let (elapsed, positions) = days.entry(date).or_default();
            *elapsed += stop.timestamp_micros() - cursor.timestamp_micros();
            positions.insert(&s.position);
            cursor = stop;
        }
        let place = network[&(s.cid, s.start)];
        if place.group_size >= 5 && place.rank <= 5 && place.tie_count < place.group_size {
            top_five_count += 1;
        }
    }
    let (&versatile_day, (_, positions)) = days
        .iter()
        .min_by_key(|(_, (_, p))| Reverse(p.len()))
        .unwrap();
    let first = window.start.date_naive();
    let last = (window.cutoff - TimeDelta::microseconds(1)).date_naive();
    let mut week_start = first;
    let mut best = 0;
    // Every optimal seven-day window can be shifted left until it ends
    // on an active day or starts on January 1.
    for &date in days.keys() {
        let start = (date - TimeDelta::days(6)).max(first);
        let total = days
            .range(start..=start + TimeDelta::days(6))
            .map(|(_, (t, _))| t)
            .sum();
        if total > best {
            best = total;
            week_start = start;
        }
    }
    rows.sort_by_key(|s| Reverse(s.source_micros));
    let sessions = rows
        .into_iter()
        .take(10)
        .map(|s| {
            let key = (s.cid, s.start);
            PersonalSession {
                start: s.stop - TimeDelta::microseconds(s.source_micros),
                callsign: s.callsign.clone(),
                artcc: s.artcc.clone(),
                category: s.category(),
                seconds: seconds(s.source_micros),
                network: network[&key],
                local: local.get(&key).copied(),
            }
        })
        .collect();
    PersonalRecords {
        sessions,
        top_five_count,
        week_start,
        week_end: last.min(week_start + TimeDelta::days(6)),
        week_seconds: seconds(best),
        versatile_day,
        versatile_positions: positions.len(),
        facility_count: facilities.len(),
        airport_count: airports.len(),
        frequent_collaborators,
    }
}

pub fn complete(
    rows: &[Session],
    network: &mut Scope,
    areas: &mut BTreeMap<String, Scope>,
    window: &crate::Window,
) {
    let mut controllers = BTreeMap::<_, Vec<_>>::new();
    let mut by_area = BTreeMap::<_, Vec<_>>::new();
    for s in rows {
        controllers.entry(s.cid).or_default().push(s);
        if let Some(id) = &s.artcc {
            by_area.entry(id).or_default().push(s);
        }
    }
    let mut global = Ranks::new();
    let mut local = Ranks::new();
    rank_sessions(&rows.iter().collect::<Vec<_>>(), network, &mut global);
    for (id, group) in by_area {
        rank_sessions(&group, areas.get_mut(id).unwrap(), &mut local);
    }
    let collaborators = frequent(rows);
    for (cid, group) in controllers {
        network.controllers.get_mut(&cid).unwrap().personal_records = Some(personal(
            group,
            &global,
            &local,
            collaborators.get(&cid).copied().unwrap_or(0),
            window,
        ));
    }
}
