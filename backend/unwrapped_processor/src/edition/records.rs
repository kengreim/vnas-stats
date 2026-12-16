//! Continuous staffing is the union of touching or overlapping sessions.
//! No grace interval is added for a reconnect.
use super::{Session, Timestamp, seconds};
use chrono::NaiveDate;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub start: Timestamp,
    pub end: Timestamp,
    pub seconds: f64,
    pub controller_count: usize,
    pub artcc_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Coverage {
    pub longest: Run,
    pub fully_staffed_days: usize,
    #[serde(skip)]
    pub micros: i64,
}

fn duration((start, end): (Timestamp, Timestamp)) -> i64 {
    end.timestamp_micros() - start.timestamp_micros()
}

// All subsets retain the ordering by start time. Count contributors only for
// the winning interval, including sessions entirely contained within it.
pub fn coverage(rows: &[&Session]) -> Coverage {
    let mut current = (rows[0].start, rows[0].stop);
    let mut best = current;
    let mut micros = 0;
    let mut fully_staffed_days = 0;
    let mut finish = |span: (Timestamp, Timestamp)| {
        micros += duration(span);
        if duration(span) > duration(best) {
            best = span;
        }
        let midnights = (span.1.date_naive() - span.0.date_naive()).num_days() as usize;
        fully_staffed_days +=
            midnights.saturating_sub(usize::from(span.0.time() != chrono::NaiveTime::MIN));
    };
    for s in &rows[1..] {
        if s.start > current.1 {
            finish(current);
            current = (s.start, s.stop);
        } else {
            current.1 = current.1.max(s.stop);
        }
    }
    finish(current);
    let mut controllers = BTreeSet::new();
    let mut artccs = BTreeSet::new();
    for s in rows
        .iter()
        .filter(|s| s.start >= best.0 && s.start < best.1)
    {
        controllers.insert(s.cid);
        if let Some(id) = s.artcc.as_deref() {
            artccs.insert(id);
        }
    }
    Coverage {
        longest: Run {
            start: best.0,
            end: best.1,
            seconds: seconds(duration(best)),
            controller_count: controllers.len(),
            artcc_count: artccs.len(),
        },
        fully_staffed_days,
        micros,
    }
}

#[derive(Serialize)]
pub struct CallsignRun {
    pub callsign: String,
    pub run: Run,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Facility {
    pub id: String,
    pub staffed_seconds: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Records {
    pub longest_callsign: CallsignRun,
    pub longest_center_callsign: Option<CallsignRun>,
    pub most_staffed: BTreeMap<&'static str, Facility>,
}

pub fn records(rows: &[&Session]) -> Records {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    let mut facilities = BTreeMap::<_, Vec<_>>::new();
    for &s in rows {
        groups.entry(s.callsign.as_str()).or_default().push(s);
        let (kind, id) = match s.category().as_str() {
            "DEL" | "GND" | "TWR" | "RMP" => ("airport", s.facility.as_deref()),
            "TRACON" => ("tracon", s.facility.as_deref()),
            "CTR" => ("center", s.artcc.as_deref()),
            _ => continue,
        };
        if let Some(id) = id {
            facilities.entry((kind, id)).or_default().push(s);
        }
    }
    let callsigns: Vec<_> = groups
        .into_iter()
        .map(|(name, sessions)| (name, sessions[0].is_center(), coverage(&sessions).longest))
        .collect();
    // Take the alphabetically first group on ties.
    let winner = |center_only: bool| {
        callsigns
            .iter()
            .filter(|(_, center, _)| !center_only || *center)
            .min_by_key(|(_, _, run)| std::cmp::Reverse(duration((run.start, run.end))))
            .map(|(name, _, run)| CallsignRun {
                callsign: name.to_string(),
                run: run.clone(),
            })
    };
    let mut leaders = BTreeMap::new();
    for ((kind, id), sessions) in facilities {
        let micros = coverage(&sessions).micros;
        let best = leaders.entry(kind).or_insert((id, micros));
        if micros > best.1 {
            *best = (id, micros);
        }
    }
    Records {
        longest_callsign: winner(false).unwrap(),
        longest_center_callsign: winner(true),
        most_staffed: leaders
            .into_iter()
            .map(|(kind, (id, micros))| {
                (
                    kind,
                    Facility {
                        id: id.to_owned(),
                        staffed_seconds: seconds(micros),
                    },
                )
            })
            .collect(),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyCount {
    pub date: NaiveDate,
    pub controller_count: usize,
}

pub fn daily_counts<'a>(
    controllers: impl Iterator<Item = &'a super::Controller>,
    busiest: NaiveDate,
) -> (DailyCount, usize) {
    let mut days = BTreeMap::new();
    for c in controllers {
        for date in c.activity.daily_seconds.keys() {
            *days.entry(*date).or_insert(0usize) += 1;
        }
    }
    let (&date, &controller_count) = days
        .iter()
        .min_by_key(|(_, n)| std::cmp::Reverse(**n))
        .unwrap();
    (
        DailyCount {
            date,
            controller_count,
        },
        days[&busiest],
    )
}
