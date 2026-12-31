//! Change Calendar, Change Types (`standard`/`normal`/`emergency`), Freeze Windows and Conflict Detection (spec §9).

use axa::prelude::*;
use axum::http::StatusCode;
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    cases::{self, Access},
    id as parse_id, invalid,
};
use crate::{
    audit,
    auth::{Caller, forbidden},
    db,
};

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/api")
        .add("/change-freezes", get(list_freezes).post(add_freeze))
        .add("/change-freezes/{id}", delete(remove_freeze))
        .add("/cases/{id}/schedule", put(schedule_change))
        .add("/changes/calendar", get(calendar))
}

fn parse_ts(raw: &str, field: &str) -> Result<Timestamp> {
    raw.trim().parse::<Timestamp>().map_err(|_| {
        invalid::<()>(format!("{field} must be an RFC 3339 timestamp with offset")).unwrap_err()
    })
}

async fn list_freezes(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    if caller.departments.is_empty() && !caller.admin {
        return forbidden("staff only");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let items: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(f) - 'tenant' FROM change_freezes f ORDER BY f.starts_at, f.name",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    format::json(json!({"items": items}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FreezeInput {
    name: String,
    starts_at: String,
    ends_at: String,
    #[serde(default)]
    reason: String,
}

async fn add_freeze(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(input): Json<FreezeInput>,
) -> Result<Response> {
    caller.require_admin()?;
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 200 {
        return invalid("name must be 1 to 200 characters");
    }
    let reason = input.reason.trim();
    if reason.chars().count() > 1000 {
        return invalid("reason is at most 1000 characters");
    }
    let starts = parse_ts(&input.starts_at, "starts_at")?;
    let ends = parse_ts(&input.ends_at, "ends_at")?;
    if ends <= starts {
        return invalid("ends_at must be after starts_at");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO change_freezes (name, starts_at, ends_at, reason) \
         VALUES ($1, $2::timestamptz, $3::timestamptz, $4) RETURNING id",
    )
    .bind(name)
    .bind(starts.to_string())
    .bind(ends.to_string())
    .bind(reason)
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "change_freeze.created",
        &id.to_string(),
        json!({"starts_at": starts.to_string(), "ends_at": ends.to_string()}),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, axum::Json(json!({"id": id}))).into_response())
}

async fn remove_freeze(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Response> {
    caller.require_admin()?;
    let id = parse_id(&id)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let removed = sqlx::query("DELETE FROM change_freezes WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if removed.rows_affected() == 0 {
        return Err(Error::NotFound);
    }
    audit::record(
        &mut tx,
        &caller.sub,
        "change_freeze.deleted",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScheduleInput {
    change_type: String,
    planned_start: String,
    planned_end: String,
}

/// Other open changes on this case's assets in the window: those the caller could see in the
/// calendar, and how many more there are. An unseen case is as if absent, so it is not described.
async fn asset_overlaps(
    tx: &mut db::Tx,
    caller: &Caller,
    case_id: uuid::Uuid,
    starts: &str,
    ends: &str,
) -> Result<(Vec<Value>, usize)> {
    let overlaps: Vec<(Value, bool)> = sqlx::query_as(
        "SELECT jsonb_build_object( \
           'case_id', s.id, 'case_number', s.number, 'asset_tag', s.tag, \
           'planned_start', s.planned_start, 'planned_end', s.planned_end, 'subject', s.subject), \
           s.visible \
         FROM ( \
           SELECT DISTINCT c.id, c.number, a.tag, c.planned_start, c.planned_end, c.subject, \
             (c.requester = $4 OR $5::jsonb ? d.key OR ($6 AND NOT d.restricted)) AS visible \
           FROM case_assets mine \
           JOIN case_assets other ON other.asset_id = mine.asset_id AND other.case_id <> mine.case_id \
           JOIN assets a ON a.id = mine.asset_id \
           JOIN cases c ON c.id = other.case_id \
           JOIN departments d ON d.id = c.department_id \
           WHERE mine.case_id = $1 AND c.kind = 'change' \
             AND c.status NOT IN ('resolved', 'closed', 'rejected', 'cancelled') \
             AND c.planned_start IS NOT NULL AND c.planned_end IS NOT NULL \
             AND c.planned_start < $3::timestamptz AND c.planned_end > $2::timestamptz \
         ) s ORDER BY s.number, s.tag",
    )
    .bind(case_id)
    .bind(starts)
    .bind(ends)
    .bind(&caller.sub)
    .bind(caller.departments_json())
    .bind(caller.admin)
    .fetch_all(&mut **tx)
    .await?;
    let all = overlaps.len();
    let shown: Vec<Value> = overlaps
        .into_iter()
        .filter_map(|(overlap, visible)| visible.then_some(overlap))
        .collect();
    let hidden = all - shown.len();
    Ok((shown, hidden))
}

async fn schedule_change(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
    Json(input): Json<ScheduleInput>,
) -> Result<Response> {
    let case_id = parse_id(&case)?;
    if !matches!(
        input.change_type.as_str(),
        "standard" | "normal" | "emergency"
    ) {
        return invalid("change_type must be standard, normal or emergency");
    }
    let starts = parse_ts(&input.planned_start, "planned_start")?;
    let ends = parse_ts(&input.planned_end, "planned_end")?;
    if ends <= starts {
        return invalid("planned_end must be after planned_start");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (found, access) = cases::load(&mut tx, &caller, case_id, true).await?;
    if access != Access::Agent {
        return forbidden("only owning department staff may schedule a change");
    }
    if found["kind"] != "change" {
        return invalid("change scheduling applies only to change cases");
    }
    let starts_s = starts.to_string();
    let ends_s = ends.to_string();
    sqlx::query(
        "UPDATE cases SET change_type = $2, planned_start = $3::timestamptz, planned_end = $4::timestamptz WHERE id = $1",
    )
    .bind(case_id)
    .bind(&input.change_type)
    .bind(&starts_s)
    .bind(&ends_s)
    .execute(&mut *tx)
    .await?;

    let freezes: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id', id, 'name', name, 'starts_at', starts_at, 'ends_at', ends_at, 'reason', reason) \
         FROM change_freezes \
         WHERE starts_at < $2::timestamptz AND ends_at > $1::timestamptz \
         ORDER BY starts_at",
    )
    .bind(&starts_s)
    .bind(&ends_s)
    .fetch_all(&mut *tx)
    .await?;

    let (asset_overlaps, hidden_asset_overlaps) =
        asset_overlaps(&mut tx, &caller, case_id, &starts_s, &ends_s).await?;

    audit::record(
        &mut tx,
        &caller.sub,
        "case.change_scheduled",
        &case_id.to_string(),
        json!({
            "change_type": input.change_type,
            "planned_start": starts_s,
            "planned_end": ends_s,
            "freeze_conflicts": freezes.len(),
            "asset_conflicts": asset_overlaps.len() + hidden_asset_overlaps,
        }),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({
        "change_type": input.change_type,
        "planned_start": starts_s,
        "planned_end": ends_s,
        "conflicts": {
            "freezes": freezes,
            "asset_overlaps": asset_overlaps,
            "hidden_asset_overlaps": hidden_asset_overlaps,
        },
    }))
}

#[derive(Deserialize)]
struct CalendarQuery {
    from: Option<String>,
    to: Option<String>,
}

async fn calendar(
    State(ctx): State<AppContext>,
    caller: Caller,
    Query(query): Query<CalendarQuery>,
) -> Result<Response> {
    if caller.departments.is_empty() && !caller.admin {
        return forbidden("staff only");
    }
    let from = query
        .from
        .as_deref()
        .map(|v| parse_ts(v, "from").map(|t| t.to_string()))
        .transpose()?;
    let to = query
        .to
        .as_deref()
        .map(|v| parse_ts(v, "to").map(|t| t.to_string()))
        .transpose()?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let changes: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object( \
           'id', c.id, 'number', c.number, 'department', d.key, 'status', c.status, \
           'priority', c.priority, 'change_type', c.change_type, \
           'planned_start', c.planned_start, 'planned_end', c.planned_end, \
           'subject', CASE WHEN c.requester = $1 OR $2::jsonb ? d.key OR ($3 AND NOT d.restricted) \
             THEN c.subject ELSE 'Restricted change' END) \
         FROM cases c JOIN departments d ON d.id = c.department_id \
         WHERE c.kind = 'change' AND c.planned_start IS NOT NULL AND c.planned_end IS NOT NULL \
           AND (c.requester = $1 OR $2::jsonb ? d.key OR ($3 AND NOT d.restricted)) \
           AND ($4::timestamptz IS NULL OR c.planned_end >= $4::timestamptz) \
           AND ($5::timestamptz IS NULL OR c.planned_start <= $5::timestamptz) \
         ORDER BY c.planned_start, c.number LIMIT 200",
    )
    .bind(&caller.sub)
    .bind(caller.departments_json())
    .bind(caller.admin)
    .bind(from.as_deref())
    .bind(to.as_deref())
    .fetch_all(&mut *tx)
    .await?;
    let freezes: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(f) - 'tenant' FROM change_freezes f \
         WHERE ($1::timestamptz IS NULL OR f.ends_at >= $1::timestamptz) \
           AND ($2::timestamptz IS NULL OR f.starts_at <= $2::timestamptz) \
         ORDER BY f.starts_at",
    )
    .bind(from.as_deref())
    .bind(to.as_deref())
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    format::json(json!({"changes": changes, "freezes": freezes}))
}
