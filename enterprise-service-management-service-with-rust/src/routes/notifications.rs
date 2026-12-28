//! Personal inbox (§6.14). Department notices have one read receipt per person.

use std::collections::HashMap;

use axa::prelude::*;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Page, cases, id as parse_id};
use crate::{audit, auth::Caller, db};

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/api")
        .add("/notifications", get(list))
        .add("/notifications/{id}/read", post(mark_read))
}

pub(super) async fn unread(tx: &mut db::Tx, caller: &Caller) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM inbox_for($1, $2::jsonb) n WHERE NOT EXISTS \
         (SELECT 1 FROM notification_reads r WHERE r.reader = $1 AND r.notification_id = n.id)",
    )
    .bind(&caller.sub)
    .bind(caller.departments_json())
    .fetch_one(&mut **tx)
    .await?)
}

async fn list(
    State(ctx): State<AppContext>,
    caller: Caller,
    Query(mut page): Query<Page>,
) -> Result<Response> {
    page.limit.get_or_insert(50);
    let (limit, offset) = page.bounds(200)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let rows: Vec<(Uuid, Value)> = sqlx::query_as(
        "SELECT n.case_id, jsonb_build_object('id', n.id, 'case_id', n.case_id, 'kind', n.kind, \
           'state', n.state, 'created_at', n.created_at, 'read', r.notification_id IS NOT NULL) \
         FROM inbox_for($1, $2::jsonb) n LEFT JOIN notification_reads r \
           ON r.notification_id = n.id AND r.reader = $1 \
         ORDER BY n.seq DESC LIMIT $3 OFFSET $4",
    )
    .bind(&caller.sub)
    .bind(caller.departments_json())
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *tx)
    .await?;
    // Reuse the normal case access check and audit each restricted case once per page.
    let mut numbers: HashMap<Uuid, i64> = HashMap::new();
    let mut entries = Vec::with_capacity(rows.len());
    for (case, mut entry) in rows {
        let number = match numbers.entry(case) {
            std::collections::hash_map::Entry::Occupied(n) => *n.get(),
            std::collections::hash_map::Entry::Vacant(n) => {
                *n.insert(cases::notification_number(&mut tx, &caller, case).await?)
            }
        };
        entry["case_number"] = number.into();
        entries.push(entry);
    }
    tx.commit().await?;
    format::json(entries)
}

async fn mark_read(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Response> {
    let id = parse_id(&id)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let case: Option<Uuid> =
        sqlx::query_scalar("SELECT case_id FROM inbox_for($1, $2::jsonb) WHERE id = $3")
            .bind(&caller.sub)
            .bind(caller.departments_json())
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let case = case.ok_or(Error::NotFound)?;
    let receipt = sqlx::query(
        "INSERT INTO notification_reads (reader, notification_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(&caller.sub)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if receipt.rows_affected() == 1 {
        audit::record(
            &mut tx,
            &caller.sub,
            "notification.read",
            &id.to_string(),
            json!({"case_id":case}),
        )
        .await?;
    }
    tx.commit().await?;
    format::empty_json()
}
