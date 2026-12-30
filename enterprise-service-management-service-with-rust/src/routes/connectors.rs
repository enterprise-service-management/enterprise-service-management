//! External system-of-record signed outbound connectors (spec §9, OQ-4).
//!
//! Allows administrators to register HRIS, ERP, CRM, `IdP` or iPaaS endpoints with at-rest
//! encrypted HMAC signing secrets and optional department allow-lists, and lets owning-department
//! agents queue signed, idempotent, audited outbound actions from a case without leaking
//! restricted data or internal notes.

use std::fmt::Write as _;

use axa::{error::ErrorDetail, prelude::*};
use axum::http::StatusCode;
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    cases::{self, Access},
    federation::sign_envelope,
    id as parse_id, invalid,
};
use crate::{
    audit,
    auth::{Caller, forbidden},
    db, secrets,
};

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/api")
        .add("/connectors", get(list_connectors).post(create_connector))
        .add("/connectors/{id}", delete(delete_connector))
        .add("/cases/{id}/connectors/runs", get(list_case_runs))
        .add("/cases/{id}/connectors/{key}/run", post(trigger_run))
}

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 64
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn valid_idempotency_key(key: &str) -> bool {
    (1..=128).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_graphic())
}

fn generate_secret() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| Error::string(&e.to_string()))?;
    let mut hex = String::with_capacity(64);
    for b in bytes {
        let _ = write!(hex, "{b:02x}");
    }
    Ok(hex)
}

async fn list_connectors(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    caller.require_admin()?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let items: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object(
            'id', id,
            'key', key,
            'name', name,
            'system_kind', system_kind,
            'endpoint_url', endpoint_url,
            'allowed_departments', allowed_departments,
            'active', active,
            'created_at', created_at
         ) FROM connectors ORDER BY key",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    format::json(json!({"items": items}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewConnector {
    key: String,
    name: String,
    system_kind: String,
    endpoint_url: String,
    #[serde(default)]
    allowed_departments: Vec<String>,
    #[serde(default)]
    secret: Option<String>,
}

async fn create_connector(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(input): Json<NewConnector>,
) -> Result<Response> {
    caller.require_admin()?;
    if !valid_key(&input.key) {
        return invalid(
            "key must be lowercase letters, digits, hyphens or underscores (1–64 chars)",
        );
    }
    if input.name.trim().is_empty() || input.name.trim().chars().count() > 200 {
        return invalid("name must be 1 to 200 characters");
    }
    if !matches!(
        input.system_kind.as_str(),
        "hris" | "erp" | "crm" | "idp" | "ipaas" | "custom"
    ) {
        return invalid("system_kind must be hris, erp, crm, idp, ipaas or custom");
    }
    let url = input.endpoint_url.trim();
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return invalid("endpoint_url must start with https:// or http://");
    }
    let secret = match input.secret.as_deref().map(str::trim) {
        Some(s) if s.len() >= 16 => s.to_owned(),
        Some(_) => return invalid("secret must be at least 16 characters"),
        None => generate_secret()?,
    };
    let sealed = secrets::seal(&secret, &format!("{}:connector", caller.tenant))?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO connectors (key, name, system_kind, endpoint_url, secret, allowed_departments) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(&input.key)
    .bind(input.name.trim())
    .bind(&input.system_kind)
    .bind(url)
    .bind(&sealed)
    .bind(json!(&input.allowed_departments))
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| match &e {
        sqlx::Error::Database(db_err) if db_err.code().as_deref() == Some("23505") => {
            Error::CustomError(
                StatusCode::UNPROCESSABLE_ENTITY,
                ErrorDetail::new("invalid", "connector key already exists"),
            )
        }
        _ => Error::from(e),
    })?;
    audit::record(
        &mut tx,
        &caller.sub,
        "connector.created",
        &id.to_string(),
        json!({"key": input.key, "system_kind": input.system_kind}),
    )
    .await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        axum::Json(json!({
            "id": id,
            "key": input.key,
            "name": input.name.trim(),
            "system_kind": input.system_kind,
            "endpoint_url": url,
            "allowed_departments": input.allowed_departments,
            "secret": secret,
        })),
    )
        .into_response())
}

async fn delete_connector(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Response> {
    caller.require_admin()?;
    let id = parse_id(&id)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let removed: Option<String> =
        sqlx::query_scalar("DELETE FROM connectors WHERE id = $1 RETURNING key")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(key) = removed else {
        return Err(Error::NotFound);
    };
    audit::record(
        &mut tx,
        &caller.sub,
        "connector.deleted",
        &id.to_string(),
        json!({"key": key}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn list_case_runs(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Response> {
    let case_id = parse_id(&id)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (_case, access) = cases::load(&mut tx, &caller, case_id, false).await?;
    if !matches!(access, Access::Agent) {
        return forbidden("only owning department staff may inspect connector runs");
    }
    let items: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object(
            'id', r.id,
            'connector_key', c.key,
            'system_kind', c.system_kind,
            'case_id', r.case_id,
            'idempotency_key', r.idempotency_key,
            'action', r.action,
            'status', r.status,
            'attempts', r.attempts,
            'timestamp', r.timestamp_secs,
            'signature', r.signature,
            'created_at', r.created_at
         ) FROM connector_runs r
         JOIN connectors c ON c.id = r.connector_id
         WHERE r.case_id = $1
         ORDER BY r.created_at DESC",
    )
    .bind(case_id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    format::json(json!({"items": items}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunRequest {
    action: String,
    idempotency_key: String,
    #[serde(default)]
    payload: Value,
    #[serde(default)]
    confirm_restricted: bool,
}

#[derive(sqlx::FromRow)]
struct ConnectorRow {
    id: uuid::Uuid,
    system_kind: String,
    secret: String,
    allowed_departments: Value,
}

#[derive(sqlx::FromRow)]
struct ExistingRun {
    id: uuid::Uuid,
    case_id: uuid::Uuid,
    action: String,
    status: String,
    timestamp_secs: i64,
    signature: String,
}

fn replay_existing_run(
    run: &ExistingRun,
    case_id: uuid::Uuid,
    action: &str,
    key: &str,
    system_kind: &str,
    idempotency_key: &str,
) -> Result<Response> {
    if run.case_id != case_id || run.action != action {
        return Err(Error::CustomError(
            StatusCode::CONFLICT,
            ErrorDetail::new(
                "conflict",
                "idempotency_key was already used for a different case or action",
            ),
        ));
    }
    format::json(json!({
        "id": run.id,
        "connector_key": key,
        "system_kind": system_kind,
        "case_id": case_id,
        "idempotency_key": idempotency_key,
        "action": run.action,
        "status": run.status,
        "timestamp": run.timestamp_secs,
        "signature": run.signature,
        "replayed": true,
    }))
}

async fn queue_signed_run(
    tx: &mut db::Tx,
    caller: &Caller,
    conn: &ConnectorRow,
    key: &str,
    case: &Value,
    case_id: uuid::Uuid,
    input: &RunRequest,
) -> Result<Value> {
    let action = input.action.trim();
    let department = case["department"].as_str().unwrap_or("");
    let opened = secrets::open(&conn.secret, &format!("{}:connector", caller.tenant))?;
    let ts = Timestamp::now().as_second();
    let envelope = json!({
        "tenant": caller.tenant,
        "connector_key": key,
        "case_id": case_id,
        "case_number": case["number"],
        "department": department,
        "action": action,
        "idempotency_key": input.idempotency_key,
        "payload": input.payload,
    });
    let body = serde_json::to_string(&envelope).map_err(|e| Error::string(&e.to_string()))?;
    let signature = sign_envelope(&opened, ts, body.as_bytes())?;
    let run_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO connector_runs (connector_id, case_id, idempotency_key, action, status, timestamp_secs, signature, body) \
         VALUES ($1, $2, $3, $4, 'queued', $5, $6, $7) RETURNING id",
    )
    .bind(conn.id)
    .bind(case_id)
    .bind(&input.idempotency_key)
    .bind(action)
    .bind(ts)
    .bind(&signature)
    .bind(&body)
    .fetch_one(&mut **tx)
    .await?;
    audit::record(
        tx,
        &caller.sub,
        "connector.run_queued",
        &case_id.to_string(),
        json!({
            "run_id": run_id,
            "connector_key": key,
            "system_kind": conn.system_kind,
            "action": action,
        }),
    )
    .await?;
    Ok(json!({
        "id": run_id,
        "connector_key": key,
        "system_kind": conn.system_kind,
        "case_id": case_id,
        "idempotency_key": input.idempotency_key,
        "action": action,
        "status": "queued",
        "timestamp": ts,
        "signature": signature,
        "replayed": false,
    }))
}

async fn trigger_run(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path((id, key)): Path<(String, String)>,
    Json(input): Json<RunRequest>,
) -> Result<Response> {
    let case_id = parse_id(&id)?;
    let action = input.action.trim();
    if action.is_empty() || action.chars().count() > 120 {
        return invalid("action must be 1 to 120 characters");
    }
    if !valid_idempotency_key(&input.idempotency_key) {
        return invalid("idempotency_key must be 1 to 128 visible ASCII characters");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (case, access) = cases::load(&mut tx, &caller, case_id, false).await?;
    if !matches!(access, Access::Agent) {
        return forbidden("only owning department staff may run external connectors");
    }
    let department = case["department"].as_str().unwrap_or("");
    let restricted = case["restricted"].as_bool().unwrap_or(false);
    if restricted && !input.confirm_restricted {
        return invalid(
            "running an external connector on a restricted case requires confirm_restricted: true",
        );
    }
    let conn: Option<ConnectorRow> = sqlx::query_as(
        "SELECT id, system_kind, secret, allowed_departments FROM connectors WHERE key = $1 AND active",
    )
    .bind(&key)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(conn) = conn else {
        return Err(Error::NotFound);
    };
    let allowed: Vec<String> =
        serde_json::from_value(conn.allowed_departments.clone()).unwrap_or_default();
    if !allowed.is_empty() && !allowed.iter().any(|d| d == department) {
        return forbidden("connector is not permitted for this case's department");
    }
    let existing: Option<ExistingRun> = sqlx::query_as(
        "SELECT id, case_id, action, status, timestamp_secs, signature \
         FROM connector_runs WHERE connector_id = $1 AND idempotency_key = $2",
    )
    .bind(conn.id)
    .bind(&input.idempotency_key)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(run) = existing {
        tx.commit().await?;
        return replay_existing_run(
            &run,
            case_id,
            action,
            &key,
            &conn.system_kind,
            &input.idempotency_key,
        );
    }
    let out = queue_signed_run(&mut tx, &caller, &conn, &key, &case, case_id, &input).await?;
    tx.commit().await?;
    format::json(out)
}
