use super::{Session, Timestamp};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Peak {
    pub at: Timestamp,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Crew {
    pub artcc_id: String,
    pub at: Timestamp,
    pub count: usize,
    pub callsign: String,
    pub matched_artcc_peak: bool,
}

impl Crew {
    pub fn preferred_to(&self, other: &Self) -> bool {
        use std::cmp::Reverse;
        let priority = |c: &Self| (c.count, c.matched_artcc_peak, Reverse(c.at));
        priority(self) > priority(other)
    }
}

pub struct Staffing {
    pub peak: Peak,
    pub staffed_micros: i64,
    pub center_micros: i64,
    pub crews: BTreeMap<i32, Crew>,
}

pub fn measure(rows: &[&Session], artcc: Option<&str>) -> Staffing {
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
    let mut active = BTreeMap::new();
    let mut staffed_micros = 0;
    let mut active_centers = 0usize;
    let mut center_micros = 0;
    let mut crews: BTreeMap<i32, Crew> = BTreeMap::new();
    let mut previous = peak.at;
    for changes in events.chunk_by(|a, b| a.0 == b.0) {
        let at = changes[0].0;
        let elapsed = at.timestamp_micros() - previous.timestamp_micros();
        if !active.is_empty() {
            staffed_micros += elapsed;
        }
        if active_centers > 0 {
            center_micros += elapsed;
        }
        previous = at;
        for &(_, starts, s) in changes {
            let center = usize::from(s.suffix().eq_ignore_ascii_case("CTR"));
            if starts {
                active_centers += center;
                active.insert(s.cid, s);
            } else {
                active_centers -= center;
                active.remove(&s.cid);
            }
        }
        let count = active.len();
        if count > peak.count {
            peak = Peak { at, count };
        }
        if let Some(id) = artcc {
            for (&cid, s) in &active {
                if crews.get(&cid).is_none_or(|old| count > old.count) {
                    crews.insert(
                        cid,
                        Crew {
                            artcc_id: id.to_owned(),
                            at,
                            count,
                            callsign: s.callsign.clone(),
                            matched_artcc_peak: false,
                        },
                    );
                }
            }
        }
    }
    for crew in crews.values_mut() {
        crew.matched_artcc_peak = crew.count == peak.count;
    }
    Staffing {
        peak,
        staffed_micros,
        center_micros,
        crews,
    }
}
