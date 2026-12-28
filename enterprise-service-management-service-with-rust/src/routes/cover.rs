//! One direct deputy per approver and department (§6.5).

use axa::prelude::*;
use enterprise_service_management_domain::workflow;
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{admin::department_id, id as parse_id, invalid};
use crate::{
    audit,
    auth::{Caller, forbidden},
    db,
};

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/api")
        .add("/approval-cover", get(list).put(save))
        .add("/approval-cover/{id}/revoke", post(revoke))
}

async fn list(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let rows = db::rows(
        &mut tx,
        "SELECT jsonb_build_object('id', a.id, 'department', d.key, 'deputy', a.deputy, \
            'starts_at', a.starts_at, 'ends_at', a.ends_at) \
         FROM approval_cover a JOIN departments d ON d.id = a.department_id \
         WHERE a.delegator = $1 AND a.ends_at > statement_timestamp() ORDER BY d.key",
        &[&caller.sub],
    )
    .await?;
    format::json(rows)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cover {
    department: String,
    deputy: String,
    starts_at: Option<Timestamp>,
    ends_at: Timestamp,
}

async fn save(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(cover): Json<Cover>,
) -> Result<Response> {
    if !caller.works_in(&cover.department) {
        return forbidden("you can arrange cover only in your departments");
    }
    if !workflow::valid_subject(&cover.deputy) || cover.deputy == caller.sub {
        return invalid("give another agent's subject id (1 to 200 characters)");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let department = department_id(&mut tx, &cover.department).await?;
    // Compare at database precision, using the same clock as the decision check.
    // A fresh id prevents a stale revocation from deleting a replacement.
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO approval_cover (department_id, delegator, deputy, starts_at, ends_at) \
         SELECT $1, $2, $3, coalesce($4::timestamptz, statement_timestamp()), $5::timestamptz \
         WHERE $5::timestamptz > greatest($4::timestamptz, statement_timestamp()) \
         ON CONFLICT (tenant, department_id, delegator) DO UPDATE SET id = excluded.id, \
           deputy = excluded.deputy, starts_at = excluded.starts_at, ends_at = excluded.ends_at \
         RETURNING id",
    )
    .bind(department)
    .bind(&caller.sub)
    .bind(&cover.deputy)
    .bind(cover.starts_at.map(|t| t.to_string()))
    .bind(cover.ends_at.to_string())
    .fetch_optional(&mut *tx)
    .await?;
    let Some(id) = id else {
        return invalid("cover must end after its start and in the future");
    };
    audit::record(
        &mut tx,
        &caller.sub,
        "approval_cover.set",
        &id.to_string(),
        json!({"department_id": department, "deputy": cover.deputy}),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({"id": id}))
}

async fn revoke(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Response> {
    let id = parse_id(&id)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let detail: Option<Value> = sqlx::query_scalar(
        "DELETE FROM approval_cover WHERE id = $1 AND delegator = $2 \
         RETURNING jsonb_build_object('department_id', department_id, 'deputy', deputy)",
    )
    .bind(id)
    .bind(&caller.sub)
    .fetch_optional(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "approval_cover.revoked",
        &id.to_string(),
        detail.ok_or(Error::NotFound)?,
    )
    .await?;
    tx.commit().await?;
    format::empty_json()
}
