//! The part of SCIM 2.0 (RFC 7644) an identity provider needs to create and deactivate users (spec §7.3).
//! Departments come from the token's attributes, not from here.

use axa::prelude::*;
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{id as parse_id, invalid};
use crate::{audit, auth::Caller, db};

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/scim/v2")
        .add("/Users", get(list).post(add))
        .add("/Users/{id}", get(show).patch(patch).delete(deactivate))
}

const USER_SCHEMA: &str = "urn:ietf:params:scim:schemas:core:2.0:User";

fn resource(row: &Value) -> Value {
    let emails = match row["email"].as_str() {
        Some(e) => json!([{"value": e, "primary": true}]),
        None => json!([]),
    };
    json!({
        "schemas": [USER_SCHEMA],
        "id": row["id"],
        "userName": row["user_name"],
        "externalId": row["external_id"],
        "displayName": row["display_name"],
        "emails": emails,
        "active": row["active"],
        "preferredLanguage": row["preferred_language"],
        "languages": row["languages"],
        "department": row["department"],
        "location": row["location"],
        "manager": row["manager"],
    })
}

async fn find(tx: &mut db::Tx, id: uuid::Uuid) -> Result<Value> {
    let row: Option<Value> = sqlx::query_scalar("SELECT to_jsonb(u) FROM users u WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
    row.ok_or(Error::NotFound)
}

#[derive(Deserialize)]
struct Search {
    filter: Option<String>,
}

/// Supports the one filter providers use to find a user: `userName eq "…"`.
async fn list(
    State(ctx): State<AppContext>,
    caller: Caller,
    Query(search): Query<Search>,
) -> Result<Response> {
    caller.require_admin()?;
    let name = match &search.filter {
        None => None,
        Some(f) => match f
            .strip_prefix("userName eq \"")
            .and_then(|r| r.strip_suffix('"'))
        {
            Some(n) => Some(n.to_string()),
            None => return invalid("only 'userName eq \"…\"' is supported"),
        },
    };
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let rows: Vec<Value> = sqlx::query_scalar("SELECT to_jsonb(u) FROM users u WHERE $1::text IS NULL OR user_name = $1 ORDER BY user_name LIMIT 500")
        .bind(name)
        .fetch_all(&mut *tx)
        .await?;
    let resources: Vec<Value> = rows.iter().map(resource).collect();
    format::json(
        json!({"schemas": ["urn:ietf:params:scim:api:messages:2.0:ListResponse"], "totalResults": resources.len(), "Resources": resources}),
    )
}

async fn show(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Response> {
    caller.require_admin()?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    format::json(resource(&find(&mut tx, parse_id(&id)?).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewUser {
    user_name: String,
    external_id: Option<String>,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    emails: Vec<Email>,
    active: Option<bool>,
    #[serde(default)]
    preferred_language: Option<String>,
    #[serde(default)]
    languages: Option<Vec<String>>,
    #[serde(default)]
    department: Option<String>,
    #[serde(default)]
    location: Option<String>,
    #[serde(default)]
    manager: Option<String>,
}

#[derive(Deserialize)]
struct Email {
    value: String,
}

fn clean_lang(code: &str) -> Option<String> {
    let c = code.trim().to_ascii_lowercase();
    ((2..=5).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'))
        .then_some(c)
}

async fn add(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(user): Json<NewUser>,
) -> Result<Response> {
    caller.require_admin()?;
    let preferred = match user.preferred_language.as_deref() {
        Some(raw) => clean_lang(raw).ok_or_else(|| {
            Error::CustomError(
                StatusCode::UNPROCESSABLE_ENTITY,
                axa::error::ErrorDetail::new("invalid", "invalid preferredLanguage"),
            )
        })?,
        None => "en".to_owned(),
    };
    let languages: Vec<String> = match user.languages {
        Some(list) if !list.is_empty() => list
            .iter()
            .map(|s| clean_lang(s))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| {
                Error::CustomError(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    axa::error::ErrorDetail::new("invalid", "invalid language code in languages"),
                )
            })?,
        _ => vec![preferred.clone()],
    };
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO users \
           (user_name, external_id, display_name, email, active, preferred_language, languages, department, location, manager) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
    )
    .bind(&user.user_name)
    .bind(&user.external_id)
    .bind(&user.display_name)
    .bind(user.emails.first().map(|e| &e.value))
    .bind(user.active.unwrap_or(true))
    .bind(&preferred)
    .bind(&languages)
    .bind(user.department.as_deref().map(str::trim).filter(|s| !s.is_empty()))
    .bind(user.location.as_deref().map(str::trim).filter(|s| !s.is_empty()))
    .bind(user.manager.as_deref().map(str::trim).filter(|s| !s.is_empty()))
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "user.provisioned",
        &id.to_string(),
        json!({}),
    )
    .await?;
    let row = find(&mut tx, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(resource(&row))).into_response())
}

#[derive(Deserialize)]
struct Patch {
    #[serde(rename = "Operations")]
    operations: Vec<Operation>,
}

#[derive(Deserialize)]
struct Operation {
    op: String,
    path: Option<String>,
    value: Value,
}

/// `replace` of `active`, with or without a `path`.
fn wanted_active(patch: &Patch) -> Option<bool> {
    let as_bool = |v: &Value| {
        v.as_bool()
            .or_else(|| v.as_str().and_then(|s| s.to_ascii_lowercase().parse().ok()))
    };
    patch
        .operations
        .iter()
        .filter(|o| o.op.eq_ignore_ascii_case("replace"))
        .find_map(|o| match &o.path {
            Some(p) if p == "active" => as_bool(&o.value),
            Some(_) => None,
            None => as_bool(&o.value["active"]),
        })
}

async fn set_active(
    ctx: &AppContext,
    caller: &Caller,
    id: uuid::Uuid,
    active: bool,
) -> Result<Value> {
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    sqlx::query("UPDATE users SET active = $2 WHERE id = $1")
        .bind(id)
        .bind(active)
        .execute(&mut *tx)
        .await?;
    let row = find(&mut tx, id).await?;
    let action = if active {
        "user.activated"
    } else {
        "user.deactivated"
    };
    audit::record(&mut tx, &caller.sub, action, &id.to_string(), json!({})).await?;
    tx.commit().await?;
    Ok(row)
}

async fn patch(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
    Json(patch): Json<Patch>,
) -> Result<Response> {
    caller.require_admin()?;
    let Some(active) = wanted_active(&patch) else {
        return invalid("only replacing 'active' is supported");
    };
    format::json(resource(
        &set_active(&ctx, &caller, parse_id(&id)?, active).await?,
    ))
}

/// Deactivates rather than deletes: the audit trail keeps referring to the person.
async fn deactivate(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Response> {
    caller.require_admin()?;
    set_active(&ctx, &caller, parse_id(&id)?, false).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
