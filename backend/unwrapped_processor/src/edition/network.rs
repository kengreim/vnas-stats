//! Count distinct active ARTCCs, independent of the number of sectors open.
use super::{Session, Timestamp, seconds};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Breadth {
    pub peak_at: Option<Timestamp>,
    pub peak_artccs: Vec<String>,
    pub peak_count: usize,
    pub seconds_by_count: Vec<f64>,
    pub seconds_at_least: Vec<f64>,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Exclusive {
    pub only_artcc_seconds: f64,
    pub only_center_artcc_seconds: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Network {
    pub staffing: Breadth,
    pub center_staffing: Breadth,
    #[serde(skip)]
    pub exclusive: BTreeMap<String, Exclusive>,
}

#[derive(Default)]
struct Counter<'a> {
    active: BTreeMap<&'a str, usize>,
    unmapped: usize,
    peak_at: Option<Timestamp>,
    peak: Vec<String>,
    durations: Vec<i64>,
    exclusive: BTreeMap<&'a str, i64>,
}

impl<'a> Counter<'a> {
    fn change(&mut self, id: Option<&'a str>, starts: bool) {
        if let Some(id) = id {
            let value = self.active.entry(id).or_default();
            if starts {
                *value += 1;
            } else {
                *value -= 1;
                if *value == 0 {
                    self.active.remove(id);
                }
            }
        } else if starts {
            self.unmapped += 1;
        } else {
            self.unmapped -= 1;
        }
    }

    fn record(&mut self, start: Timestamp, end: Timestamp) {
        if start == end {
            return;
        }
        let elapsed = end.timestamp_micros() - start.timestamp_micros();
        let n = self.active.len();
        if n > self.peak.len() {
            self.peak_at = Some(start);
            self.peak = self.active.keys().map(|id| id.to_string()).collect();
        }
        if self.durations.len() <= n {
            self.durations.resize(n + 1, 0);
        }
        self.durations[n] += elapsed;
        // An unknown location prevents a claim of exclusive service.
        if n == 1 && self.unmapped == 0 {
            *self
                .exclusive
                .entry(self.active.first_key_value().unwrap().0)
                .or_default() += elapsed;
        }
    }

    fn finish(self) -> Breadth {
        let mut at_least = self.durations.clone();
        for i in (1..at_least.len()).rev() {
            at_least[i - 1] += at_least[i];
        }
        Breadth {
            peak_at: self.peak_at,
            peak_count: self.peak.len(),
            peak_artccs: self.peak,
            seconds_by_count: self.durations.into_iter().map(seconds).collect(),
            seconds_at_least: at_least.into_iter().map(seconds).collect(),
        }
    }
}

pub fn measure(events: &[(Timestamp, bool, &Session)], window: &crate::Window) -> Network {
    let mut all = Counter::default();
    let mut center = Counter::default();
    let mut last = window.start;
    for &(at, starts, s) in events {
        all.record(last, at);
        center.record(last, at);
        all.change(s.artcc.as_deref(), starts);
        if s.is_center() {
            center.change(s.artcc.as_deref(), starts);
        }
        last = at;
    }
    all.record(last, window.cutoff);
    center.record(last, window.cutoff);
    let mut exclusive = BTreeMap::<String, Exclusive>::new();
    for (&id, &micros) in &all.exclusive {
        exclusive
            .entry(id.to_owned())
            .or_default()
            .only_artcc_seconds = seconds(micros);
    }
    for (&id, &micros) in &center.exclusive {
        exclusive
            .entry(id.to_owned())
            .or_default()
            .only_center_artcc_seconds = seconds(micros);
    }
    Network {
        staffing: all.finish(),
        center_staffing: center.finish(),
        exclusive,
    }
}
