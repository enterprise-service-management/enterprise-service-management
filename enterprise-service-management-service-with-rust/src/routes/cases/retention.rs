//! Managing case retention, holds and manual erasure (§6.15).

use axa::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Access, invalid, load, parse_id};
use crate::{
    audit,
    auth::{Caller, forbidden},
    db,
    routes::admin::department_id,
};

pub(in crate::routes) fn routes() -> Routes {
    Routes::new()
        .prefix("/api")
        .add("/retention", put(policy))
        .add("/cases/{id}/legal-hold", put(hold))
        .add("/cases/{id}/erase", post(erase))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    department: String,
    retention_days: i32,
}

async fn policy(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(new): Json<Policy>,
) -> Result<Response> {
    caller.require_admin()?;
    if !caller.works_in(&new.department) {
        return forbidden("only an administrator in the department can set retention");
    }
    if !(0..=36500).contains(&new.retention_days) {
        return invalid("retention must be 1 to 36500 days, or 0 to disable");
    }
    let mut tx = db::begin_retention(&ctx.db, &caller.tenant).await?;
    let id = department_id(&mut tx, &new.department).await?;
    let changed = sqlx::query(
        "UPDATE departments SET retention_days = $2 WHERE id = $1 AND retention_days <> $2",
    )
    .bind(id)
    .bind(new.retention_days)
    .execute(&mut *tx)
    .await?;
    if changed.rows_affected() == 1 {
        audit::record(
            &mut tx,
            &caller.sub,
            "retention.changed",
            &id.to_string(),
            json!({"retention_days":new.retention_days}),
        )
        .await?;
    }
    tx.commit().await?;
    format::empty_json()
}

async fn managed(tx: &mut db::Tx, caller: &Caller, case: Uuid) -> Result<Value> {
    let (found, access) = load(tx, caller, case, true).await?;
    caller.require_admin()?;
    if access != Access::Agent {
        return forbidden("only an administrator in the owning department can manage retention");
    }
    Ok(found)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hold {
    legal_hold: bool,
}

async fn hold(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
    Json(new): Json<Hold>,
) -> Result<Response> {
    let case = parse_id(&id)?;
    let mut tx = db::begin_retention(&ctx.db, &caller.tenant).await?;
    let found = managed(&mut tx, &caller, case).await?;
    if found["legal_hold"] != new.legal_hold {
        sqlx::query("UPDATE cases SET legal_hold = $2 WHERE id = $1")
            .bind(case)
            .bind(new.legal_hold)
            .execute(&mut *tx)
            .await?;
        audit::record(
            &mut tx,
            &caller.sub,
            "case.legal_hold",
            &case.to_string(),
            json!({"legal_hold":new.legal_hold}),
        )
        .await?;
    }
    tx.commit().await?;
    format::empty_json()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Confirmation {
    number: i64,
}

async fn erase(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
    Json(confirm): Json<Confirmation>,
) -> Result<Response> {
    let case = parse_id(&id)?;
    let mut tx = db::begin_retention(&ctx.db, &caller.tenant).await?;
    let found = managed(&mut tx, &caller, case).await?;
    if found["number"] != confirm.number {
        return invalid("confirm the case number");
    }
    let deleted = sqlx::query("DELETE FROM cases WHERE id = $1")
        .bind(case)
        .execute(&mut *tx)
        .await?;
    if deleted.rows_affected() != 1 {
        return invalid(
            "erasure requires a closed, rejected or cancelled case without pending mail or a hold on this or a linked case",
        );
    }
    audit::record(
        &mut tx,
        &caller.sub,
        "case.erased",
        &case.to_string(),
        json!({"status":found["status"],"source":"manual"}),
    )
    .await?;
    tx.commit().await?;
    format::empty_json()
}
