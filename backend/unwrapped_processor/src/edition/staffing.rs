use super::{Session, Timestamp, network};
use chrono::TimeDelta;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Peak {
    pub at: Timestamp,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Timeline {
    pub end: Timestamp,
    pub points: Vec<Peak>,
}

// Step function on [first point, end). Include a baseline even for quiet time.
fn timeline(steps: &[Peak], peak: Timestamp, window: &crate::Window) -> Timeline {
    let radius = TimeDelta::minutes(30);
    let start = window.start.max(peak - radius);
    let end = window.cutoff.min(peak + radius);
    let first = steps.partition_point(|p| p.at <= start);
    let last = steps.partition_point(|p| p.at < end);
    let count = if first == 0 {
        0
    } else {
        steps[first - 1].count
    };
    let mut points = vec![Peak { at: start, count }];
    points.extend_from_slice(&steps[first..last]);
    Timeline { end, points }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Crew {
    pub artcc_id: String,
    pub at: Timestamp,
    pub count: usize,
    pub callsign: String,
    pub matched_artcc_peak: bool,
    pub timeline: Timeline,
    pub session_start: Timestamp,
    pub session_end: Timestamp,
}

impl Crew {
    pub fn preferred_to(&self, other: &Self) -> bool {
        use std::cmp::Reverse;
        let priority = |c: &Self| (c.count, c.matched_artcc_peak, Reverse(c.at));
        priority(self) > priority(other)
    }
}

#[derive(Default)]
pub struct Participation {
    pub peers: BTreeSet<i32>,
    pub solo_micros: i64,
    pub openings: usize,
    pub crew: Option<Crew>,
}

pub struct Staffing {
    pub peak: Peak,
    pub timeline: Timeline,
    pub participation: BTreeMap<i32, Participation>,
    pub network: Option<network::Network>,
}

pub fn measure(rows: &[&Session], artcc: Option<&str>, window: &crate::Window) -> Staffing {
    let mut events = Vec::with_capacity(2 * rows.len());
    for &s in rows {
        events.push((s.start, true, s));
        events.push((s.stop, false, s));
    }
    // Half-open spans: remove outgoing sessions before adding reliefs, then
    // sample the size only once per instant. Equal peaks keep the earliest time.
    events.sort_unstable_by_key(|&(at, starts, _)| (at, starts));
    let mut peak = Peak {
        at: rows[0].start,
        count: 0,
    };
    let mut steps = Vec::new();
    let mut active = BTreeMap::new();
    let mut participation = BTreeMap::<i32, Participation>::new();
    let mut crews = BTreeMap::<i32, (Peak, &Session)>::new();
    let mut previous = peak.at;
    for changes in events.chunk_by(|a, b| a.0 == b.0) {
        let at = changes[0].0;
        let before = active.len();
        if artcc.is_some() && before == 1 {
            let (&cid, _) = active.first_key_value().unwrap();
            participation.entry(cid).or_default().solo_micros +=
                at.timestamp_micros() - previous.timestamp_micros();
        }
        previous = at;
        let opening = before == 0 && !changes.iter().any(|(_, _, s)| s.carry_in);
        for &(_, starts, s) in changes {
            if starts {
                if artcc.is_some() {
                    let person = participation.entry(s.cid).or_default();
                    person.openings += usize::from(opening);
                    person.peers.extend(active.keys().copied());
                    for cid in active.keys() {
                        participation.get_mut(cid).unwrap().peers.insert(s.cid);
                    }
                }
                active.insert(s.cid, s);
            } else {
                active.remove(&s.cid);
            }
        }
        let count = active.len();
        let now = Peak { at, count };
        if count != before {
            steps.push(now);
        }
        if count > peak.count {
            peak = now;
        }
        if artcc.is_some() {
            for (&cid, &s) in &active {
                if crews.get(&cid).is_none_or(|(old, _)| count > old.count) {
                    crews.insert(cid, (now, s));
                }
            }
        }
    }
    if let Some(id) = artcc {
        for (cid, (best, s)) in crews {
            let chart = timeline(&steps, best.at, window);
            participation.get_mut(&cid).unwrap().crew = Some(Crew {
                artcc_id: id.to_owned(),
                at: best.at,
                count: best.count,
                callsign: s.callsign.clone(),
                matched_artcc_peak: best.count == peak.count,
                session_start: s.start.max(chart.points[0].at),
                session_end: s.stop.min(chart.end),
                timeline: chart,
            });
        }
    }
    Staffing {
        peak,
        timeline: timeline(&steps, peak.at, window),
        participation,
        network: artcc.is_none().then(|| network::measure(&events, window)),
    }
}
