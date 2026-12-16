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
    if n < if controller { 20 } else { 2 } {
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
