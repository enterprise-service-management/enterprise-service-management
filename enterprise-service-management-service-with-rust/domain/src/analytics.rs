//! Resolution figures and a simple process map from case transitions (spec §6.13).

use std::collections::BTreeMap;

use serde::Serialize;

/// Minimum responses required before a department's satisfaction average is reported.
pub const MIN_SURVEY_GROUP: usize = 5;

/// Average rating (1.0–5.0, rounded to 2 decimal places) and response count,
/// suppressed (`None`) when fewer than [`MIN_SURVEY_GROUP`] responses exist.
#[must_use]
pub fn satisfaction(ratings: &[u8]) -> Option<(usize, f64)> {
    if ratings.len() < MIN_SURVEY_GROUP {
        return None;
    }
    let sum: u64 = ratings.iter().map(|&r| u64::from(r)).sum();
    #[allow(clippy::cast_precision_loss)]
    let mean = (sum as f64 / ratings.len() as f64 * 100.0).round() / 100.0;
    Some((ratings.len(), mean))
}

/// The nearest-rank percentile of `values`, or none for no values.
#[must_use]
pub fn percentile(values: &[i64], percent: u8) -> Option<i64> {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let rank = (sorted.len() * usize::from(percent.min(100))).div_ceil(100);
    sorted.get(rank.saturating_sub(1)).copied()
}

/// One step between two statuses, over every case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Edge {
    /// Status left.
    pub from: String,
    /// Status entered.
    pub to: String,
    /// How often.
    pub count: usize,
    /// Median seconds spent in `from` before this step.
    pub median_seconds: i64,
}

/// The directly-follows graph of `(case, status, entered_at_seconds)` rows, in any order.
/// Edges are ordered by median time, longest first: the head of the list is the bottleneck.
#[must_use]
pub fn process_map(mut rows: Vec<(String, String, i64)>) -> Vec<Edge> {
    rows.sort_by(|a, b| (&a.0, a.2).cmp(&(&b.0, b.2)));
    let mut waits: BTreeMap<(String, String), Vec<i64>> = BTreeMap::new();
    for pair in rows.windows(2) {
        if let [a, b] = pair
            && a.0 == b.0
        {
            waits
                .entry((a.1.clone(), b.1.clone()))
                .or_default()
                .push(b.2 - a.2);
        }
    }
    let mut edges: Vec<Edge> = waits
        .into_iter()
        .map(|((from, to), times)| Edge {
            from,
            to,
            count: times.len(),
            median_seconds: percentile(&times, 50).unwrap_or(0),
        })
        .collect();
    edges.sort_by_key(|e| std::cmp::Reverse(e.median_seconds));
    edges
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn satisfaction_suppresses_small_groups() {
        assert_eq!(satisfaction(&[]), None);
        assert_eq!(satisfaction(&[5, 4, 5, 3]), None);
        assert_eq!(satisfaction(&[5, 4, 5, 3, 4]), Some((5, 4.2)));
    }

    #[test]
    fn percentiles_by_nearest_rank() {
        assert_eq!(percentile(&[], 50), None);
        assert_eq!(percentile(&[3, 1, 2], 50), Some(2));
        assert_eq!(percentile(&[1, 2, 3, 4], 90), Some(4));
        assert_eq!(percentile(&[7], 0), Some(7));
    }

    #[test]
    fn process_map_stays_within_a_case() {
        let row = |c: &str, s: &str, t| (c.to_string(), s.to_string(), t);
        let edges = process_map(vec![
            row("a", "resolved", 100),
            row("a", "new", 0),
            row("b", "new", 50),
            row("b", "waiting", 60),
        ]);
        assert_eq!(edges.len(), 2);
        assert_eq!(
            (edges[0].from.as_str(), edges[0].median_seconds),
            ("new", 100)
        );
    }
}
