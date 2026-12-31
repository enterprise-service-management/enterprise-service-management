//! Reusable agent operational runbooks attachable to incidents and changes (spec §9).

use axa::prelude::*;
use axum::http::StatusCode;
use enterprise_service_management_domain::workflow::{self, Step, StepKind, StepState};
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Map, Value, json};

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
        .add("/runbooks", get(list).post(save))
        .add("/runbooks/{id}", delete(remove))
        .add("/cases/{id}/runbooks/{key}/apply", post(apply_to_case))
}

fn valid_slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

async fn list(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    if caller.departments.is_empty() && !caller.admin {
        return forbidden("staff only");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let items: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object( \
           'id', r.id, 'key', r.key, 'title', r.title, 'description', r.description, \
           'department', d.key, 'department_name', d.name, 'steps', r.steps, 'created_at', r.created_at) \
         FROM runbooks r JOIN departments d ON d.id = r.department_id \
         WHERE $1 OR $2::jsonb ? d.key \
         ORDER BY r.title, r.key",
    )
    .bind(caller.admin)
    .bind(caller.departments_json())
    .fetch_all(&mut *tx)
    .await?;
    format::json(json!({"items": items}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunbookInput {
    key: String,
    title: String,
    #[serde(default)]
    description: String,
    department: String,
    steps: Vec<Step>,
}

async fn save(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(input): Json<RunbookInput>,
) -> Result<Response> {
    if !caller.works_in(&input.department) {
        caller.require_admin()?;
    }
    if !valid_slug(&input.key) {
        return invalid(
            "key must be lowercase letters, digits, hyphens or underscores (1–64 chars)",
        );
    }
    if input.title.trim().is_empty() {
        return invalid("title is required");
    }
    let problems = workflow::check(&input.steps);
    if !problems.is_empty() {
        return invalid(problems.join("; "));
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let dept_id: Option<uuid::Uuid> =
        sqlx::query_scalar("SELECT id FROM departments WHERE key = $1")
            .bind(&input.department)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(dept_id) = dept_id else {
        return invalid(format!("no department '{}'", input.department));
    };
    for step in &input.steps {
        let exists: Option<uuid::Uuid> =
            sqlx::query_scalar("SELECT id FROM departments WHERE key = $1")
                .bind(&step.department)
                .fetch_optional(&mut *tx)
                .await?;
        if exists.is_none() {
            return invalid(format!(
                "step '{}' names unknown department '{}'",
                step.key, step.department
            ));
        }
    }
    // The key may be another department's: replacing it takes a member of that one, or an
    // administrator. The condition is part of the write, so there is no gap to slip through.
    let id: Option<uuid::Uuid> = sqlx::query_scalar(
        "INSERT INTO runbooks (key, title, description, department_id, steps) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (tenant, key) DO UPDATE SET \
           title = EXCLUDED.title, description = EXCLUDED.description, \
           department_id = EXCLUDED.department_id, steps = EXCLUDED.steps \
         WHERE $6 OR runbooks.department_id IN (SELECT id FROM departments WHERE $7::jsonb ? key) \
         RETURNING id",
    )
    .bind(&input.key)
    .bind(input.title.trim())
    .bind(input.description.trim())
    .bind(dept_id)
    .bind(serde_json::to_value(&input.steps)?)
    .bind(caller.require_admin().is_ok())
    .bind(caller.departments_json())
    .fetch_optional(&mut *tx)
    .await?;
    let Some(id) = id else {
        return forbidden("this runbook belongs to another department");
    };
    audit::record(
        &mut tx,
        &caller.sub,
        "runbook.saved",
        &id.to_string(),
        json!({"key": input.key, "department": input.department, "steps": input.steps.len()}),
    )
    .await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"id": id, "key": input.key})),
    )
        .into_response())
}

async fn remove(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Response> {
    caller.require_admin()?;
    let id = parse_id(&id)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let key: Option<String> =
        sqlx::query_scalar("DELETE FROM runbooks WHERE id = $1 RETURNING key")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(key) = key else {
        return Err(Error::NotFound);
    };
    audit::record(
        &mut tx,
        &caller.sub,
        "runbook.deleted",
        &id.to_string(),
        json!({"key": key}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// Attaches a reusable runbook's steps inside an open tenant transaction and returns the step count.
pub(super) async fn attach_in_tx(
    tx: &mut db::Tx,
    caller: &Caller,
    case_id: uuid::Uuid,
    form_data: &Value,
    runbook_key: &str,
) -> Result<usize> {
    let steps_val: Option<Value> = sqlx::query_scalar("SELECT steps FROM runbooks WHERE key = $1")
        .bind(runbook_key)
        .fetch_optional(&mut **tx)
        .await?;
    let Some(steps_val) = steps_val else {
        return Err(Error::NotFound);
    };
    let steps: Vec<Step> = serde_json::from_value(steps_val)?;
    let prefix = format!("rb:{runbook_key}:");
    let already: i64 =
        sqlx::query_scalar("SELECT count(*) FROM tasks WHERE case_id = $1 AND key LIKE $2")
            .bind(case_id)
            .bind(format!("{prefix}%"))
            .fetch_one(&mut **tx)
            .await?;
    if already > 0 {
        return invalid(format!(
            "runbook '{runbook_key}' has already been applied to this case"
        ));
    }
    let base_pos: i32 =
        sqlx::query_scalar("SELECT coalesce(max(position) + 1, 0) FROM tasks WHERE case_id = $1")
            .bind(case_id)
            .fetch_one(&mut **tx)
            .await?;
    let form_map = form_data.as_object().cloned().unwrap_or_else(Map::new);
    let states = workflow::start(&steps, &form_map);
    let now = Timestamp::now();
    for (offset, (step, state)) in steps.iter().zip(states).enumerate() {
        let dept_id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM departments WHERE key = $1")
            .bind(&step.department)
            .fetch_one(&mut **tx)
            .await?;
        let prefixed_key = format!("{prefix}{}", step.key);
        let prefixed_deps: Vec<String> = step
            .depends_on
            .iter()
            .map(|d| format!("{prefix}{d}"))
            .collect();
        let due_at = step
            .due_hours
            .filter(|_| state == StepState::Ready)
            .map(|h| {
                now.checked_add(jiff::SignedDuration::from_hours(i64::from(h)))
                    .map(|t| t.to_string())
            })
            .transpose()
            .map_err(Error::wrap)?;
        let pos = base_pos.saturating_add(i32::try_from(offset).unwrap_or(0));
        sqlx::query(
            "INSERT INTO tasks \
               (case_id, position, key, title, department_id, kind, state, depends_on, due_hours, due_at, approver, approvers, quorum) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10::timestamptz, $11, $12, $13)",
        )
        .bind(case_id)
        .bind(pos)
        .bind(&prefixed_key)
        .bind(&step.title)
        .bind(dept_id)
        .bind(if step.kind == StepKind::Approval { "approval" } else { "work" })
        .bind(state.as_str())
        .bind(sqlx::types::Json(&prefixed_deps))
        .bind(step.due_hours.and_then(|h| i32::try_from(h).ok()))
        .bind(due_at)
        .bind(&step.approver)
        .bind(sqlx::types::Json(&step.approvers))
        .bind(i32::try_from(step.quorum.unwrap_or(1)).unwrap_or(1))
        .execute(&mut **tx)
        .await?;
    }
    audit::record(
        tx,
        &caller.sub,
        "case.runbook_applied",
        &case_id.to_string(),
        json!({"runbook": runbook_key, "steps_added": steps.len()}),
    )
    .await?;
    Ok(steps.len())
}

/// Attaches a reusable runbook's steps (with optional approval gates) to an active case.
async fn apply_to_case(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path((case_str, runbook_key)): Path<(String, String)>,
) -> Result<Response> {
    let case_id = parse_id(&case_str)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (found, access) = cases::load(&mut tx, &caller, case_id, true).await?;
    if access != Access::Agent {
        return forbidden("only the owning department may apply a runbook to a case");
    }
    if matches!(
        found["status"].as_str(),
        Some("closed" | "rejected" | "cancelled")
    ) {
        return invalid("cannot apply a runbook to a closed, rejected or cancelled case");
    }
    let steps_added =
        attach_in_tx(&mut tx, &caller, case_id, &found["form_data"], &runbook_key).await?;
    tx.commit().await?;
    format::json(json!({"runbook": runbook_key, "steps_added": steps_added}))
}
