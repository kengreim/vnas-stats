use super::{Session, Timestamp, seconds};
use chrono::{Datelike, NaiveDate};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Callsign {
    pub callsign: String,
    pub seconds: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub session_count: usize,
    pub total_seconds: f64,
    pub position_count: usize,
    pub active_days: usize,
    pub daily_seconds: BTreeMap<NaiveDate, f64>,
    pub monthly_seconds: [f64; 12],
    pub busiest_day: NaiveDate,
    pub top_callsigns: Vec<Callsign>,
}

// Input is ordered by start time, with overlaps per CID already removed.
// A callsign can have several controllers on position at the same time.
pub fn summarize(rows: &[&Session]) -> Activity {
    let mut days = BTreeMap::new();
    let mut months = [0i64; 12];
    let mut positions = BTreeSet::new();
    let mut callsigns: BTreeMap<&str, (Timestamp, i64)> = BTreeMap::new();
    for s in rows {
        positions.insert(&s.position);
        let (last, micros) = callsigns.entry(&s.callsign).or_insert((s.start, 0));
        if s.stop > *last {
            *micros += s.stop.timestamp_micros() - (*last).max(s.start).timestamp_micros();
            *last = s.stop;
        }
        let mut cursor = s.start;
        while cursor < s.stop {
            let date = cursor.date_naive();
            let midnight = date
                .succ_opt()
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc();
            let end = midnight.min(s.stop);
            let elapsed = end.timestamp_micros() - cursor.timestamp_micros();
            *days.entry(date).or_insert(0i64) += elapsed;
            months[date.month0() as usize] += elapsed;
            cursor = end;
        }
    }
    let mut top: Vec<_> = callsigns.into_iter().collect();
    // Stable sort preserves alphabetical tie order from the map.
    top.sort_by_key(|(_, (_, micros))| std::cmp::Reverse(*micros));
    let top_callsigns = top
        .into_iter()
        .take(3)
        .map(|(name, (_, micros))| Callsign {
            callsign: name.to_owned(),
            seconds: seconds(micros),
        })
        .collect();
    let busiest_day = *days
        .iter()
        .min_by_key(|(_, micros)| std::cmp::Reverse(**micros))
        .unwrap()
        .0;
    Activity {
        session_count: rows.len(),
        total_seconds: seconds(months.iter().sum()),
        position_count: positions.len(),
        active_days: days.len(),
        busiest_day,
        daily_seconds: days.into_iter().map(|(d, t)| (d, seconds(t))).collect(),
        monthly_seconds: months.map(seconds),
        top_callsigns,
    }
}
