//! Opt-in public service-status / outage advisories for the self-service portal (spec §9).
//!
//! Advisories are explicitly authored and published by staff or administrators so internal or
//! restricted case subjects are never automatically exposed on the portal.

use axa::prelude::*;
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{id as parse_id, invalid};
use crate::{
    audit,
    auth::{Caller, forbidden},
    db,
};

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/api")
        .add("/status-notices", get(list_notices).post(create_notice))
        .add("/status-notices/{id}", delete(delete_notice))
}

#[derive(Deserialize)]
struct NoticeFilter {
    #[serde(default)]
    all: bool,
}

async fn list_notices(
    State(ctx): State<AppContext>,
    caller: Caller,
    Query(filter): Query<NoticeFilter>,
) -> Result<Response> {
    if filter.all && caller.departments.is_empty() && !caller.admin {
        return forbidden("staff only");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let items: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(n) - 'tenant' FROM status_notices n \
         WHERE n.active OR $1 \
         ORDER BY array_position(ARRAY['outage', 'degraded', 'maintenance', 'info'], n.severity), n.created_at DESC \
         LIMIT 50",
    )
    .bind(filter.all)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    format::json(json!({"items": items}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoticeInput {
    title: String,
    body: String,
    severity: String,
}

async fn create_notice(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(input): Json<NoticeInput>,
) -> Result<Response> {
    if caller.departments.is_empty() && !caller.admin {
        return forbidden("staff or administrators only");
    }
    let title = input.title.trim();
    let body = input.body.trim();
    if title.is_empty() || title.chars().count() > 200 {
        return invalid("title must be 1 to 200 characters");
    }
    if body.is_empty() || body.chars().count() > 2000 {
        return invalid("body must be 1 to 2000 characters");
    }
    if !matches!(
        input.severity.as_str(),
        "info" | "maintenance" | "degraded" | "outage"
    ) {
        return invalid("severity must be info, maintenance, degraded or outage");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO status_notices (title, body, severity, created_by) \
         VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(title)
    .bind(body)
    .bind(&input.severity)
    .bind(&caller.sub)
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "status_notice.created",
        &id.to_string(),
        json!({"severity": input.severity}),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, axum::Json(json!({"id": id}))).into_response())
}

async fn delete_notice(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Response> {
    caller.require_admin()?;
    let id = parse_id(&id)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let removed = sqlx::query("DELETE FROM status_notices WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if removed.rows_affected() == 0 {
        return Err(Error::NotFound);
    }
    audit::record(
        &mut tx,
        &caller.sub,
        "status_notice.deleted",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
