//! Admission under the authenticated subject, before handler work (§7.5a).

use axa::{Error, Result, error::ErrorDetail};
use axum::http::{Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::{audit, auth::Caller, db};

#[derive(Clone, Copy)]
pub(crate) struct Limits {
    reads: u32,
    writes: u32,
}

impl Limits {
    pub(crate) fn from_env() -> Result<Self> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let allowance = |name: &str, default| {
            let Some(value) = lookup(name) else {
                return Ok(default);
            };
            value
                .parse::<u32>()
                .ok()
                .filter(|&n| n > 0)
                .ok_or_else(|| Error::string(&format!("{name} must be a positive integer")))
        };
        Ok(Self {
            reads: allowance("ESM_READS_PER_MINUTE", 600)?,
            writes: allowance("ESM_WRITES_PER_MINUTE", 120)?,
        })
    }

    /// Count even a failed handler or a replay. Serializing on the counter row
    /// makes the last available slot exclusive across all instances.
    pub(crate) async fn admit(
        self,
        tx: &mut db::Tx,
        caller: &Caller,
        method: &Method,
    ) -> Result<Option<Response>> {
        let (bucket, limit) = if matches!(*method, Method::GET | Method::HEAD) {
            ("read", self.reads)
        } else {
            ("write", self.writes)
        };
        // Creating the first department bootstraps the tenant.
        let usage: Option<(i64, i32)> = sqlx::query_as(
            "INSERT INTO request_windows AS w (tenant, subject, bucket, resets_at, hits) \
             SELECT id, $1, $2, statement_timestamp() + interval '60 seconds', 1 \
             FROM tenants WHERE id = current_setting('esm.tenant') \
             ON CONFLICT (tenant, subject, bucket) DO UPDATE SET \
               hits = CASE WHEN w.resets_at <= statement_timestamp() THEN 1 ELSE w.hits + 1 END, \
               resets_at = CASE WHEN w.resets_at <= statement_timestamp() THEN excluded.resets_at ELSE w.resets_at END \
             RETURNING hits, greatest(1, ceil(extract(epoch FROM resets_at - clock_timestamp())))::int",
        ).bind(&caller.sub).bind(bucket).fetch_optional(&mut **tx).await?;
        let Some((hits, seconds)) = usage else {
            return Ok(None);
        };
        if hits <= i64::from(limit) {
            return Ok(None);
        }
        if hits == i64::from(limit) + 1 {
            audit::record(tx, &caller.sub, "rate.limited", bucket, json!({})).await?;
        }
        let error = Error::CustomError(
            StatusCode::TOO_MANY_REQUESTS,
            ErrorDetail::new(
                "rate_limited",
                format!("Too many {bucket} requests. Try again in {seconds} seconds."),
            ),
        );
        Ok(Some(
            ([(header::RETRY_AFTER, seconds.to_string())], error).into_response(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configuration_requires_positive_limits() {
        let limits =
            Limits::from_lookup(|name| name.contains("READS").then(|| "25".to_owned())).unwrap();
        assert_eq!((limits.reads, limits.writes), (25, 120));
        for invalid in ["0", "-1", "abc", ""] {
            assert!(Limits::from_lookup(|_| Some(invalid.into())).is_err());
        }
    }
}
