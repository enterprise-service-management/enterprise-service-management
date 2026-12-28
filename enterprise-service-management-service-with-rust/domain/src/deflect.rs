//! Suggests knowledge articles and catalogue items for a question in plain words (spec §6.2).
//!
//! Lexical overlap weighted by how rare each word is. No language model is involved.

use std::collections::BTreeSet;

const STOP_WORDS: &[&str] = &[
    "a", "an", "and", "are", "can", "do", "for", "how", "i", "in", "is", "it", "me", "my", "need",
    "of", "on", "or", "please", "the", "to", "want", "we", "what", "with", "you",
];

/// The meaningful words of a text, lower-cased, with a plural `s` removed.
#[must_use]
pub fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|w| w.len() > 1 && !STOP_WORDS.contains(&w.as_str()))
        .map(|w| match w.strip_suffix('s') {
            Some(stem) if stem.len() > 2 && !stem.ends_with('s') => stem.to_string(),
            _ => w,
        })
        .collect()
}

/// The indexes of the best matching documents with their scores, best first. A score is the share of
/// the question's weight a document covers, from 0 to 1; anything under `minimum` is left out.
#[must_use]
pub fn rank(question: &str, documents: &[String], minimum: f64, limit: usize) -> Vec<(usize, f64)> {
    let asked = words(question);
    let docs: Vec<BTreeSet<String>> = documents.iter().map(|d| words(d)).collect();
    #[allow(clippy::cast_precision_loss)]
    let weights: Vec<(&String, f64)> = asked
        .iter()
        .map(|w| {
            let seen = docs.iter().filter(|d| d.contains(w)).count();
            (w, (1.0 + docs.len() as f64 / (1.0 + seen as f64)).ln())
        })
        .collect();
    let whole: f64 = weights.iter().map(|w| w.1).sum();
    if whole <= 0.0 {
        return Vec::new();
    }
    let mut scored: Vec<(usize, f64)> = docs
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let hit: f64 = weights
                .iter()
                .filter(|w| d.contains(w.0))
                .map(|w| w.1)
                .sum();
            (i, hit / whole)
        })
        .filter(|(_, score)| *score > 0.0 && *score >= minimum)
        .collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    scored.truncate(limit);
    scored
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_relevant_article_and_nothing_for_noise() {
        let docs = vec![
            "Resetting your password: use the self service portal".to_string(),
            "Booking annual leave in the HR system".to_string(),
        ];
        let got = rank("How do I reset my passwords?", &docs, 0.3, 3);
        assert_eq!(got.first().map(|g| g.0), Some(0));
        assert_eq!(got.len(), 1);
        assert!(rank("the of and", &docs, 0.0, 3).is_empty());
        assert!(rank("zebra", &docs, 0.0, 3).is_empty());
    }
}
