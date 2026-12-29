//! Successful case writes only (§9). The receipt and the write commit together.

use axa::{Error, Result, error::ErrorDetail};
use axum::{
    http::{HeaderMap, HeaderValue, StatusCode},
    response::Response,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{auth::Caller, db};

pub(super) enum Retry {
    Unkeyed,
    First { key: [u8; 32], input: [u8; 32] },
    Replay(Uuid),
}

impl Retry {
    pub(super) async fn check(
        tx: &mut db::Tx,
        caller: &Caller,
        headers: &HeaderMap,
        operation: impl Serialize,
    ) -> Result<Self> {
        let mut keys = headers.get_all("idempotency-key").iter();
        let Some(header) = keys.next() else {
            return Ok(Self::Unkeyed);
        };
        let bytes = header.as_bytes();
        if keys.next().is_some()
            || !(1..=128).contains(&bytes.len())
            || !bytes.iter().all(u8::is_ascii_graphic)
        {
            return Err(Error::BadRequest(
                "send one Idempotency-Key of 1 to 128 visible ASCII characters without spaces"
                    .into(),
            ));
        }
        let key: [u8; 32] = Sha256::digest(serde_json::to_vec(&(&caller.sub, bytes))?).into();
        let mut value = serde_json::to_value(operation)?;
        value.sort_all_objects();
        let input: [u8; 32] = Sha256::digest(serde_json::to_vec(&value)?).into();

        // Wait for a concurrent first attempt, then read its outcome in a fresh
        // statement. A rollback leaves no claim to clear or time out.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended(current_setting('esm.tenant') || encode($1, 'hex'), 3))")
            .bind(key.as_slice()).execute(&mut **tx).await?;
        // Lock even an expired row before any audit write. The cleanup job
        // takes row locks first too, then appends its audit event.
        let existing: Option<(Uuid, bool, bool)> = sqlx::query_as(
            "SELECT case_id, input_hash = $2, expires_at > statement_timestamp() \
             FROM request_receipts WHERE key_hash = $1 FOR UPDATE",
        )
        .bind(key.as_slice())
        .bind(input.as_slice())
        .fetch_optional(&mut **tx)
        .await?;
        match existing {
            Some((case, true, true)) => Ok(Self::Replay(case)),
            Some((_, false, true)) => Err(Error::CustomError(
                StatusCode::CONFLICT,
                ErrorDetail::new(
                    "idempotency_conflict",
                    "This idempotency key was already used for a different request.",
                ),
            )),
            Some((_, _, false)) | None => Ok(Self::First { key, input }),
        }
    }

    pub(super) async fn save(self, tx: &mut db::Tx, case: Uuid) -> Result<()> {
        if let Self::First { key, input } = self {
            sqlx::query(
                "INSERT INTO request_receipts (key_hash, input_hash, case_id) VALUES ($1,$2,$3) \
                 ON CONFLICT (tenant, key_hash) DO UPDATE SET input_hash = excluded.input_hash, \
                 case_id = excluded.case_id, expires_at = excluded.expires_at",
            )
            .bind(key.as_slice())
            .bind(input.as_slice())
            .bind(case)
            .execute(&mut **tx)
            .await?;
        }
        Ok(())
    }
}

pub(super) fn replay(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert("idempotent-replayed", HeaderValue::from_static("true"));
    response
}
