//! Similar wording: a deterministic local vector for a text, and cosine similarity between two.
//!
//! Uses signed FNV-1a feature hashing over normalized words and character trigrams into a
//! fixed-size L2-normalized vector (`DIMS = 128`), with no external API call or model download.
//! It compares spelling, not meaning. Texts that share words, or parts of words, score higher, so
//! it forgives typos and inflections. The same thing said in other words can score nothing, and
//! common phrases can make unrelated requests score high. The "semantic" in the name says more
//! than it does.

/// Fixed embedding dimension stored per case when local semantic deduplication is enabled.
pub const DIMS: usize = 128;

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn add_feature(vec: &mut [f32; DIMS], bytes: &[u8], weight: f32) {
    let h = fnv1a_64(bytes);
    #[allow(clippy::cast_possible_truncation)]
    let idx = (h as usize) % DIMS;
    let sign = if (h >> 63) == 0 { 1.0_f32 } else { -1.0_f32 };
    vec[idx] += sign * weight;
}

/// Computes an L2-normalized local feature vector for `text`, or an empty vector when `text`
/// contains no alphanumeric tokens.
#[must_use]
pub fn embed(text: &str) -> Vec<f32> {
    let mut vec = [0.0_f32; DIMS];
    let mut any = false;
    for raw in text.split(|c: char| !c.is_alphanumeric()) {
        let token = raw.to_ascii_lowercase();
        if token.len() < 2 {
            continue;
        }
        any = true;
        // Whole-word feature (higher weight) plus overlapping character 3-grams for fuzzy matching.
        add_feature(&mut vec, token.as_bytes(), 2.0);
        let padded = format!("_{token}_");
        let chars: Vec<char> = padded.chars().collect();
        for win in chars.windows(3) {
            let tri: String = win.iter().collect();
            add_feature(&mut vec, tri.as_bytes(), 1.0);
        }
    }
    if !any {
        return Vec::new();
    }
    let norm = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm <= f32::EPSILON {
        return Vec::new();
    }
    vec.into_iter().map(|v| v / norm).collect()
}

/// Cosine similarity in `[0.0, 1.0]` between two L2-normalized vectors of equal length.
#[must_use]
pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    dot.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_compares_wording_not_meaning() {
        let score = |a: &str, b: &str| cosine(&embed(a), &embed(b));
        let same_fault = score(
            "Wi-Fi keeps dropping",
            "Wireless network disconnects constantly",
        );
        assert!(same_fault < 0.25, "no shared words: {same_fault}");
        let same_phrasing = score(
            "Please can you help me with my leave request",
            "Please can you help me with the meeting room projector",
        );
        assert!(same_phrasing > 0.25, "shared phrasing: {same_phrasing}");
    }

    #[test]
    fn tickets_with_shared_wording_score_far_higher_than_unrelated_ones() {
        let a = embed("Laptop display keeps flickering after docking");
        let b = embed("My laptop screen flickers whenever docked");
        let c = embed("Payroll holiday allowance question for HR");
        let ab = cosine(&a, &b);
        let ac = cosine(&a, &c);
        assert!(ab > 0.25, "expected high similarity, got {ab}");
        assert!(ab > ac + 0.20, "expected {ab} >> {ac}");
        assert!(embed("   !!!  ").is_empty());
    }
}
