//! Department-owned agent macros / canned responses (spec §6.3).

use axa::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{admin::department_id, id as parse_id, invalid};
use crate::{
    audit,
    auth::{Caller, forbidden},
    db,
};

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/api")
        .add("/macros", get(list).post(add))
        .add("/macros/{id}", put(edit).delete(remove))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MacroInput {
    department: String,
    name: String,
    body: String,
    #[serde(default)]
    target_status: Option<String>,
    #[serde(default)]
    internal: bool,
}

fn validate_input(input: &MacroInput) -> Result<()> {
    if input.name.trim().is_empty() || input.name.chars().count() > 120 {
        return invalid("name is required and at most 120 characters");
    }
    if input.body.trim().is_empty() || input.body.chars().count() > 10_000 {
        return invalid("body is required and at most 10000 characters");
    }
    if let Some(status) = &input.target_status
        && !matches!(status.as_str(), "in_progress" | "waiting" | "resolved")
    {
        return invalid("target_status must be in_progress, waiting, or resolved");
    }
    Ok(())
}

async fn list(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    if caller.departments.is_empty() && !caller.admin {
        return forbidden("staff only");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id', m.id, 'department', d.key, 'name', m.name, \
           'body', m.body, 'target_status', m.target_status, 'internal', m.internal, \
           'created_at', m.created_at) \
         FROM agent_macros m JOIN departments d ON d.id = m.department_id \
         WHERE $1 OR $2::jsonb ? d.key \
         ORDER BY d.key, m.name, m.id LIMIT 500",
    )
    .bind(caller.admin)
    .bind(caller.departments_json())
    .fetch_all(&mut *tx)
    .await?;
    format::json(rows)
}

async fn add(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(input): Json<MacroInput>,
) -> Result<Response> {
    if !caller.works_in(&input.department) && !caller.admin {
        return forbidden("only the department's staff manage its macros");
    }
    validate_input(&input)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let dept = department_id(&mut tx, &input.department).await?;
    let id: uuid::Uuid = match sqlx::query_scalar(
        "INSERT INTO agent_macros (department_id, name, body, target_status, internal) \
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(dept)
    .bind(input.name.trim())
    .bind(input.body.trim())
    .bind(input.target_status.as_deref())
    .bind(input.internal)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(id) => id,
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
            return invalid("a macro with that name already exists in this department");
        }
        Err(e) => return Err(e.into()),
    };
    audit::record(
        &mut tx,
        &caller.sub,
        "macro.created",
        &id.to_string(),
        json!({"department": input.department, "target_status": input.target_status, "internal": input.internal}),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({"id": id}))
}

#[derive(sqlx::FromRow)]
struct ExistingMacro {
    department_key: String,
}

async fn edit(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
    Json(input): Json<MacroInput>,
) -> Result<Response> {
    let id = parse_id(&id)?;
    validate_input(&input)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let existing: Option<ExistingMacro> = sqlx::query_as(
        "SELECT d.key AS department_key FROM agent_macros m \
         JOIN departments d ON d.id = m.department_id WHERE m.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(existing) = existing else {
        return Err(Error::NotFound);
    };
    if !caller.works_in(&existing.department_key) && !caller.admin {
        return forbidden("only the department's staff manage its macros");
    }
    if !caller.works_in(&input.department) && !caller.admin {
        return forbidden("only the department's staff manage its macros");
    }
    let dept = department_id(&mut tx, &input.department).await?;
    match sqlx::query(
        "UPDATE agent_macros SET department_id = $2, name = $3, body = $4, target_status = $5, internal = $6 \
         WHERE id = $1",
    )
    .bind(id)
    .bind(dept)
    .bind(input.name.trim())
    .bind(input.body.trim())
    .bind(input.target_status.as_deref())
    .bind(input.internal)
    .execute(&mut *tx)
    .await
    {
        Ok(_) => {}
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
            return invalid("a macro with that name already exists in this department");
        }
        Err(e) => return Err(e.into()),
    }
    audit::record(
        &mut tx,
        &caller.sub,
        "macro.updated",
        &id.to_string(),
        json!({"department": input.department, "target_status": input.target_status, "internal": input.internal}),
    )
    .await?;
    tx.commit().await?;
    format::empty_json()
}

async fn remove(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Response> {
    caller.require_admin()?;
    let id = parse_id(&id)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let existing: Option<ExistingMacro> = sqlx::query_as(
        "SELECT d.key AS department_key FROM agent_macros m \
         JOIN departments d ON d.id = m.department_id WHERE m.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(existing) = existing else {
        return Err(Error::NotFound);
    };
    sqlx::query("DELETE FROM agent_macros WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "macro.deleted",
        &id.to_string(),
        json!({"department": existing.department_key}),
    )
    .await?;
    tx.commit().await?;
    format::empty_json()
}
