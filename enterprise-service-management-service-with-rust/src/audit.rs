//! Writes to the hash-chained audit log, in the same transaction as the change it records (spec §6.10).

use axa::Result;
use enterprise_service_management_domain::audit::{Entry, hash};
use serde_json::Value;

use crate::db::Tx;

/// Appends one entry. Writers of one tenant take turns, so the chain never forks.
///
/// The departments whose cases the entry is about are recorded beside it, for readers. When one of
/// them is restricted, `detail` gains a random `salt`: a reader shown the entry without its actor
/// and detail cannot then find them again by trying values against the hash.
///
/// # Errors
///
/// When the database refuses.
pub async fn record(
    tx: &mut Tx,
    actor: &str,
    action: &str,
    subject: &str,
    detail: Value,
) -> Result<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended(current_setting('esm.tenant'), 0))")
        .execute(&mut **tx)
        .await?;
    let last: Option<(i64, String)> =
        sqlx::query_as("SELECT seq, hash FROM audit_log ORDER BY seq DESC LIMIT 1")
            .fetch_optional(&mut **tx)
            .await?;
    let (seq, previous) = last.map_or((1, String::new()), |(s, h)| (s + 1, h));
    let (departments, restricted, salt): (Vec<uuid::Uuid>, bool, String) = sqlx::query_as(
        "SELECT coalesce(array_agg(a.id), '{}'), coalesce(bool_or(d.restricted), false), \
           gen_random_uuid()::text \
         FROM audit_departments($1, $2) AS a(id) LEFT JOIN departments d ON d.id = a.id",
    )
    .bind(subject)
    .bind(&detail)
    .fetch_one(&mut **tx)
    .await?;
    let mut detail = detail;
    if restricted && let Some(fields) = detail.as_object_mut() {
        fields.insert("salt".to_owned(), Value::String(salt));
    }
    let at_micros = jiff::Timestamp::now().as_microsecond();
    let entry = Entry {
        seq,
        at_micros,
        actor,
        action,
        subject,
        detail: &detail,
    };
    let digest = hash(&previous, &entry);
    sqlx::query(
        "INSERT INTO audit_log (seq, at_micros, actor, action, subject, detail, prev_hash, hash) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(seq)
    .bind(at_micros)
    .bind(actor)
    .bind(action)
    .bind(subject)
    .bind(&detail)
    .bind(previous)
    .bind(digest)
    .execute(&mut **tx)
    .await?;
    sqlx::query("INSERT INTO audit_scopes (seq, department_id) SELECT $1, unnest($2::uuid[])")
        .bind(seq)
        .bind(departments)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// seq, at, actor, action, subject, detail, previous hash, hash.
type Row = (i64, i64, String, String, String, Value, String, String);

/// Recomputes the chain. Gives the number of entries, or the first that does not hold.
///
/// Removal of the newest entries cannot be seen from the chain alone (spec §12).
///
/// # Errors
///
/// When the database refuses.
pub async fn verify(tx: &mut Tx) -> Result<std::result::Result<i64, i64>> {
    let entries: Vec<Row> = sqlx::query_as(
        "SELECT seq, at_micros, actor, action, subject, detail, prev_hash, hash FROM audit_log ORDER BY seq",
    )
    .fetch_all(&mut **tx)
    .await?;
    let mut previous = String::new();
    let mut expected = 1;
    for (seq, at_micros, actor, action, subject, detail, prev_hash, stored) in entries {
        let entry = Entry {
            seq,
            at_micros,
            actor: &actor,
            action: &action,
            subject: &subject,
            detail: &detail,
        };
        if seq != expected || prev_hash != previous || hash(&previous, &entry) != stored {
            return Ok(Err(expected));
        }
        previous = stored;
        expected += 1;
    }
    Ok(Ok(expected - 1))
}
