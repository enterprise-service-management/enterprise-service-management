//! The hash chain that makes the audit log tamper-evident (spec §6.10).

use std::fmt::Write as _;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// What one audit entry records.
#[derive(Debug, Clone)]
pub struct Entry<'a> {
    /// Position in the tenant's chain, from one.
    pub seq: i64,
    /// When, as microseconds since the Unix epoch.
    pub at_micros: i64,
    /// Who.
    pub actor: &'a str,
    /// What was done.
    pub action: &'a str,
    /// What it was done to.
    pub subject: &'a str,
    /// The particulars.
    pub detail: &'a Value,
}

/// The hash of an entry, chained to the one before it (empty for the first).
#[must_use]
pub fn hash(previous: &str, entry: &Entry<'_>) -> String {
    // A JSON array is unambiguous: no field can run into the next. Object keys are sorted by serde_json.
    let text = json!([
        previous,
        entry.seq,
        entry.at_micros,
        entry.actor,
        entry.action,
        entry.subject,
        entry.detail
    ])
    .to_string();
    Sha256::digest(text.as_bytes())
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            // Writing to a String cannot fail.
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_change_changes_the_hash() {
        let detail = json!({"b":1,"a":2});
        let base = Entry {
            seq: 1,
            at_micros: 5,
            actor: "ann",
            action: "x",
            subject: "y",
            detail: &detail,
        };
        let h = hash("", &base);
        assert_eq!(h.len(), 64);
        assert_eq!(h, hash("", &base.clone()));
        assert_ne!(h, hash("0", &base));
        assert_ne!(
            h,
            hash(
                "",
                &Entry {
                    actor: "bob",
                    ..base.clone()
                }
            )
        );
        assert_ne!(
            h,
            hash(
                "",
                &Entry {
                    seq: 2,
                    ..base.clone()
                }
            )
        );
        assert_ne!(
            h,
            hash(
                "",
                &Entry {
                    detail: &json!({"a":2,"b":2}),
                    ..base
                }
            )
        );
    }
}
