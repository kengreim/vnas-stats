use super::{Session, Timestamp, seconds};
use chrono::{Datelike, NaiveDate, TimeDelta, Timelike};
use serde::Serialize;
use std::cmp::Reverse;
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
    pub longest_active_day_streak: usize,
    pub daily_seconds: BTreeMap<NaiveDate, f64>,
    pub monthly_seconds: [f64; 12],
    pub busiest_month: usize,
    pub busiest_month_percent: f64,
    pub weekday_seconds: [f64; 7],
    pub hourly_seconds: [f64; 24],
    pub busiest_weekday: usize,
    pub busiest_hour: usize,
    pub busiest_weekday_hour: WeekdayHour,
    pub busiest_day: NaiveDate,
    pub top_callsigns: Vec<Callsign>,
    pub categories: BTreeMap<String, Category>,
}

#[derive(Debug, Serialize)]
pub struct Category {
    pub seconds: f64,
    pub percent: f64,
    #[serde(skip)]
    pub micros: i64,
}

#[derive(Debug, Serialize)]
pub struct WeekdayHour {
    pub weekday: usize,
    pub hour: usize,
    pub seconds: f64,
}

fn highest(values: &[i64]) -> usize {
    values
        .iter()
        .enumerate()
        .min_by_key(|(_, v)| Reverse(**v))
        .unwrap()
        .0
}

fn streak(days: &BTreeMap<NaiveDate, i64>) -> usize {
    let (mut next, mut run, mut best) = (None, 0, 0);
    for &date in days.keys() {
        run = if next == Some(date) { run + 1 } else { 1 };
        next = date.succ_opt();
        best = best.max(run);
    }
    best
}

// Split at every UTC hour, including midnight and the possibly partial final hour.
fn hours(mut cursor: Timestamp, stop: Timestamp, mut visit: impl FnMut(NaiveDate, usize, i64)) {
    while cursor < stop {
        let date = cursor.date_naive();
        let hour = cursor.hour();
        let boundary = date.and_hms_opt(hour, 0, 0).unwrap().and_utc() + TimeDelta::hours(1);
        let end = boundary.min(stop);
        visit(
            date,
            hour as usize,
            end.timestamp_micros() - cursor.timestamp_micros(),
        );
        cursor = end;
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hour {
    pub elapsed_seconds: f64,
    pub average_controllers: Option<f64>,
}

pub fn profile(window: &crate::Window, activity: &Activity) -> [Hour; 24] {
    let mut elapsed = [0; 24];
    hours(window.start, window.cutoff, |_, h, t| elapsed[h] += t);
    std::array::from_fn(|h| {
        let elapsed_seconds = seconds(elapsed[h]);
        Hour {
            elapsed_seconds,
            average_controllers: (elapsed[h] > 0)
                .then(|| activity.hourly_seconds[h] / elapsed_seconds),
        }
    })
}

// Input is ordered by start time, with overlaps per CID already removed.
// A callsign can have several controllers on position at the same time.
pub fn summarize(rows: &[&Session]) -> Activity {
    let mut days = BTreeMap::new();
    let mut months = [0i64; 12];
    let mut weekdays = [0i64; 7];
    let mut hourly = [0i64; 24];
    let mut week = [0i64; 168];
    let mut categories = BTreeMap::new();
    let mut positions = BTreeSet::new();
    let mut callsigns: BTreeMap<&str, (Timestamp, i64)> = BTreeMap::new();
    for s in rows {
        positions.insert(&s.position);
        let (last, micros) = callsigns.entry(&s.callsign).or_insert((s.start, 0));
        if s.stop > *last {
            *micros += s.stop.timestamp_micros() - (*last).max(s.start).timestamp_micros();
            *last = s.stop;
        }
        *categories.entry(s.category()).or_insert(0i64) += s.micros();
        hours(s.start, s.stop, |date, hour, elapsed| {
            let weekday = date.weekday().num_days_from_monday() as usize;
            *days.entry(date).or_insert(0i64) += elapsed;
            months[date.month0() as usize] += elapsed;
            weekdays[weekday] += elapsed;
            hourly[hour] += elapsed;
            week[weekday * 24 + hour] += elapsed;
        });
    }
    let mut top: Vec<_> = callsigns.into_iter().collect();
    // Stable sort preserves alphabetical tie order from the map.
    top.sort_by_key(|(_, (_, micros))| Reverse(*micros));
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
        .min_by_key(|(_, micros)| Reverse(**micros))
        .unwrap()
        .0;
    let month = highest(&months);
    let slot = highest(&week);
    let total = months.iter().sum();
    let percent = |t: i64| 100.0 * t as f64 / total as f64;
    Activity {
        session_count: rows.len(),
        total_seconds: seconds(total),
        position_count: positions.len(),
        active_days: days.len(),
        longest_active_day_streak: streak(&days),
        daily_seconds: days.into_iter().map(|(d, t)| (d, seconds(t))).collect(),
        monthly_seconds: months.map(seconds),
        busiest_month: month + 1,
        busiest_month_percent: percent(months[month]),
        weekday_seconds: weekdays.map(seconds),
        hourly_seconds: hourly.map(seconds),
        busiest_weekday: highest(&weekdays) + 1,
        busiest_hour: highest(&hourly),
        busiest_weekday_hour: WeekdayHour {
            weekday: slot / 24 + 1,
            hour: slot % 24,
            seconds: seconds(week[slot]),
        },
        busiest_day,
        top_callsigns,
        categories: categories
            .into_iter()
            .map(|(name, micros)| {
                (
                    name,
                    Category {
                        seconds: seconds(micros),
                        percent: percent(micros),
                        micros,
                    },
                )
            })
            .collect(),
    }
}
