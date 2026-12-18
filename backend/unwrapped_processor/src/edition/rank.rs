use super::{Controller, ELIGIBLE_MICROS, Session, seconds};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    pub group_size: usize,
    pub rank: usize,
    pub tie_count: usize,
    pub percentile: Option<usize>,
}

const MIN_CONTROLLERS: usize = 20;

pub type Comparisons = BTreeMap<&'static str, Comparison>;

// Ascending values give the exact number strictly below a tie group.
// All participants tied at one value receive the same descending rank.
pub fn compare<'a>(
    metric: &'static str,
    scores: impl Iterator<Item = (i64, &'a mut Comparisons)>,
    controller: bool,
) {
    let mut scores: Vec<_> = scores.collect();
    let n = scores.len();
    if n < if controller { MIN_CONTROLLERS } else { 2 } {
        return;
    }
    scores.sort_unstable_by_key(|(score, _)| *score);
    let mut lower = 0;
    for group in scores.chunk_by_mut(|a, b| a.0 == b.0) {
        let ties = group.len();
        let percentile = (n >= 10 && ties < n).then(|| 100 * lower / (n - 1));
        for (_, comparisons) in group {
            comparisons.insert(
                metric,
                Comparison {
                    group_size: n,
                    rank: n - lower - ties + 1,
                    tie_count: ties,
                    percentile,
                },
            );
        }
        lower += ties;
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ControllerTimePercentiles {
    pub overall: TimePercentiles,
    pub by_rating: BTreeMap<String, TimePercentiles>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimePercentiles {
    pub group_size: usize,
    pub p25: f64,
    pub p50: f64,
    pub p75: f64,
    pub p90: f64,
}

fn thresholds(totals: impl Iterator<Item = i64>) -> Option<TimePercentiles> {
    let mut times: Vec<_> = totals.filter(|&t| t >= ELIGIBLE_MICROS).collect();
    let group_size = times.len();
    if group_size < MIN_CONTROLLERS {
        return None;
    }
    times.sort_unstable();
    // Continuous quantiles, like PostgreSQL percentile_cont. Interpolate
    // between adjacent unrounded totals before formatting for display.
    let quantile = |percent: usize| {
        let offset = (group_size - 1) * percent;
        let lower = times[offset / 100];
        let upper = times[offset.div_ceil(100)];
        seconds(lower) + seconds(upper - lower) * (offset % 100) as f64 / 100.0
    };
    Some(TimePercentiles {
        group_size,
        p25: quantile(25),
        p50: quantile(50),
        p75: quantile(75),
        p90: quantile(90),
    })
}

pub fn controller_time_percentiles(
    controllers: &BTreeMap<i32, Controller>,
    rows: &[&Session],
) -> Option<ControllerTimePercentiles> {
    let overall = thresholds(controllers.values().map(|c| c.micros))?;
    // A controller can contribute to multiple ratings. Count each normalized
    // interval only under the user rating stored for that session.
    let mut totals = BTreeMap::<&str, BTreeMap<i32, i64>>::new();
    for s in rows {
        *totals
            .entry(&s.user_rating)
            .or_default()
            .entry(s.cid)
            .or_default() += s.micros();
    }
    let by_rating = totals
        .into_iter()
        .filter_map(|(rating, group)| {
            thresholds(group.into_values()).map(|stats| (rating.to_owned(), stats))
        })
        .collect();
    Some(ControllerTimePercentiles { overall, by_rating })
}
