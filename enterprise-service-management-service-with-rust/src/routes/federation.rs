//! Signed cross-entity federation brokering (spec §9, OQ-6).
//!
//! Enables opt-in, allow-listed ticket co-ownership, warm-transfer and child-case brokering
//! across tenants or separate ESM instances without ever weakening forced PostgreSQL RLS.
//! Internal notes are excluded by default; restricted cases require explicit confirmation.

use std::fmt::Write as _;

use axa::{error::ErrorDetail, prelude::*};
use axum::{
    body::Bytes,
    http::{HeaderMap, StatusCode},
};
use enterprise_service_management_domain::case::Status;
use hmac::{Hmac, KeyInit, Mac};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::Sha256;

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
        .add("/federation/peers", get(list_peers).post(create_peer))
        .add("/federation/peers/{id}", delete(delete_peer))
        .add("/federation/inbound", post(inbound))
        .add("/cases/{id}/federation", get(list_case_links))
        .add("/cases/{id}/federate", post(federate_case))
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

/// Computes `v1=<hex>` HMAC-SHA256 signature over `"{timestamp}:{body}"`.
///
/// # Errors
///
/// Returns an error if the HMAC key cannot be initialized.
pub fn sign_envelope(secret: &str, timestamp: i64, body: &[u8]) -> Result<String> {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes())
        .map_err(|e| Error::string(&e.to_string()))?;
    mac.update(timestamp.to_string().as_bytes());
    mac.update(b":");
    mac.update(body);
    let mut hex = String::from("v1=");
    for b in mac.finalize().into_bytes() {
        let _ = write!(hex, "{b:02x}");
    }
    Ok(hex)
}

/// Verifies `v1=<hex>` signature freshness (`<= 300s`) and HMAC match in constant time.
fn verify_envelope(secret: &str, timestamp: &str, body: &[u8], signature: &str, now: i64) -> bool {
    let fresh = timestamp
        .parse::<i64>()
        .is_ok_and(|t| now.abs_diff(t) <= 300);
    let Some(hex) = signature.strip_prefix("v1=") else {
        return false;
    };
    if hex.len() != 64 {
        return false;
    }
    let bytes: Option<Vec<u8>> = (0..hex.len())
        .step_by(2)
        .map(|i| {
            hex.get(i..i + 2)
                .and_then(|b| u8::from_str_radix(b, 16).ok())
        })
        .collect();
    let (Some(bytes), Ok(mut mac)) = (bytes, Hmac::<Sha256>::new_from_slice(secret.as_bytes()))
    else {
        return false;
    };
    mac.update(timestamp.as_bytes());
    mac.update(b":");
    mac.update(body);
    fresh && mac.verify_slice(&bytes).is_ok()
}

fn valid_peer_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 64
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

async fn list_peers(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    caller.require_admin()?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let items: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object(
            'id', id,
            'peer_key', peer_key,
            'name', name,
            'remote_tenant', remote_tenant,
            'default_catalogue_key', default_catalogue_key,
            'endpoint_url', endpoint_url,
            'active', active,
            'created_at', created_at
         ) FROM federation_peers ORDER BY peer_key",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    format::json(json!({"items": items}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewPeer {
    peer_key: String,
    name: String,
    remote_tenant: String,
    default_catalogue_key: String,
    #[serde(default)]
    endpoint_url: Option<String>,
    #[serde(default)]
    secret: Option<String>,
}

async fn create_peer(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(input): Json<NewPeer>,
) -> Result<Response> {
    caller.require_admin()?;
    if !valid_peer_key(&input.peer_key) {
        return invalid(
            "peer_key must be lowercase letters, digits, hyphens or underscores (1–64 chars)",
        );
    }
    if input.name.trim().is_empty() {
        return invalid("name is required");
    }
    if !axa::paseto::is_tenant_id(&input.remote_tenant) {
        return invalid("remote_tenant must be a valid tenant identifier");
    }
    if let Some(url) = input.endpoint_url.as_deref()
        && !url.starts_with("https://")
        && !url.starts_with("http://")
    {
        return invalid("endpoint_url must start with https:// or http://");
    }
    let secret = match input.secret.as_deref().map(str::trim) {
        Some(s) if s.len() >= 16 => s.to_owned(),
        Some(_) => return invalid("secret must be at least 16 characters"),
        None => generate_secret()?,
    };

    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let item_exists: Option<bool> =
        sqlx::query_scalar("SELECT true FROM catalogue_items WHERE key = $1 AND active")
            .bind(&input.default_catalogue_key)
            .fetch_optional(&mut *tx)
            .await?;
    if item_exists.is_none() {
        return invalid(format!(
            "no active catalogue item '{}'",
            input.default_catalogue_key
        ));
    }

    let stored_secret = crate::secrets::seal(&secret, &format!("{}:federation", caller.tenant))?;
    let id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO federation_peers (peer_key, name, remote_tenant, default_catalogue_key, endpoint_url, secret) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(&input.peer_key)
    .bind(input.name.trim())
    .bind(&input.remote_tenant)
    .bind(&input.default_catalogue_key)
    .bind(&input.endpoint_url)
    .bind(&stored_secret)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| match &e {
        sqlx::Error::Database(db_err) if db_err.code().as_deref() == Some("23505") => {
            Error::CustomError(
                StatusCode::UNPROCESSABLE_ENTITY,
                ErrorDetail::new("invalid", "peer_key already exists"),
            )
        }
        _ => Error::from(e),
    })?;

    audit::record(
        &mut tx,
        &caller.sub,
        "federation.peer.created",
        &id.to_string(),
        json!({"peer_key": input.peer_key, "remote_tenant": input.remote_tenant}),
    )
    .await?;
    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": id,
            "peer_key": input.peer_key,
            "name": input.name.trim(),
            "remote_tenant": input.remote_tenant,
            "default_catalogue_key": input.default_catalogue_key,
            "endpoint_url": input.endpoint_url,
            "active": true,
            "secret": secret,
        })),
    )
        .into_response())
}

async fn delete_peer(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Response> {
    caller.require_admin()?;
    let id = parse_id(&id)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let peer_key: Option<String> =
        sqlx::query_scalar("DELETE FROM federation_peers WHERE id = $1 RETURNING peer_key")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(peer_key) = peer_key else {
        return Err(Error::NotFound);
    };
    audit::record(
        &mut tx,
        &caller.sub,
        "federation.peer.deleted",
        &id.to_string(),
        json!({"peer_key": peer_key}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn list_case_links(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
) -> Result<Response> {
    let case = parse_id(&case)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (_, access) = cases::load(&mut tx, &caller, case, false).await?;
    if access != Access::Agent {
        return forbidden("only the owning department sees federation links");
    }
    let items: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object(
            'id', l.id,
            'peer_key', p.peer_key,
            'peer_name', p.name,
            'direction', l.direction,
            'mode', l.mode,
            'remote_tenant', l.remote_tenant,
            'remote_case_id', l.remote_case_id,
            'remote_case_number', l.remote_case_number,
            'remote_status', l.remote_status,
            'last_synced_at', l.last_synced_at,
            'delivery_status', (
                SELECT o.status FROM federation_outbox o
                WHERE o.link_id = l.id
                ORDER BY o.created_at DESC LIMIT 1
            )
         ) FROM federated_links l
         JOIN federation_peers p ON p.id = l.peer_id
         WHERE l.case_id = $1
         ORDER BY l.created_at",
    )
    .bind(case)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    format::json(json!({"items": items}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FederateInput {
    peer_key: String,
    mode: String,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    confirm_restricted: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FederationEnvelope {
    protocol: String,
    event: String,
    mode: String,
    source_tenant: String,
    source_case_id: String,
    source_case_number: i64,
    subject: String,
    description: String,
    priority: String,
    status: String,
    language: String,
    #[serde(default)]
    public_note: Option<String>,
    timestamp: i64,
}

async fn build_federation_envelope(
    tx: &mut db::Tx,
    caller: &Caller,
    case_id: uuid::Uuid,
    case_row: &Value,
    mode: &str,
    note: Option<&str>,
    now: i64,
) -> Result<FederationEnvelope> {
    // Never include internal notes in federated envelopes — only explicit note or latest public comment.
    let public_note = match note.map(str::trim).filter(|s| !s.is_empty()) {
        Some(n) => Some(n.to_owned()),
        None => {
            sqlx::query_scalar(
                "SELECT body FROM comments WHERE case_id = $1 AND NOT internal \
                 ORDER BY created_at DESC LIMIT 1",
            )
            .bind(case_id)
            .fetch_optional(&mut **tx)
            .await?
        }
    };
    Ok(FederationEnvelope {
        protocol: "esm-federation-v1".to_owned(),
        event: "case.sync".to_owned(),
        mode: mode.to_owned(),
        source_tenant: caller.tenant.clone(),
        source_case_id: case_id.to_string(),
        source_case_number: case_row["number"].as_i64().unwrap_or(0),
        subject: case_row["subject"].as_str().unwrap_or_default().to_owned(),
        description: case_row["description"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        priority: case_row["priority"].as_str().unwrap_or("medium").to_owned(),
        status: case_row["status"].as_str().unwrap_or("new").to_owned(),
        language: case_row["language"].as_str().unwrap_or("en").to_owned(),
        public_note,
        timestamp: now,
    })
}

async fn record_outbound_link(
    tx: &mut db::Tx,
    case_id: uuid::Uuid,
    peer_id: uuid::Uuid,
    remote_tenant: &str,
    endpoint_url: Option<&str>,
    envelope: &FederationEnvelope,
    payload_raw: &str,
) -> Result<uuid::Uuid> {
    let link_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO federated_links (case_id, peer_id, direction, mode, remote_tenant, remote_case_id, remote_status) \
         VALUES ($1, $2, 'outbound', $3, $4, $5, $6) \
         ON CONFLICT (tenant, peer_id, remote_case_id) DO UPDATE SET \
            mode = EXCLUDED.mode, remote_status = EXCLUDED.remote_status, last_synced_at = now() \
         RETURNING id",
    )
    .bind(case_id)
    .bind(peer_id)
    .bind(&envelope.mode)
    .bind(remote_tenant)
    .bind(case_id.to_string())
    .bind(&envelope.status)
    .fetch_one(&mut **tx)
    .await?;
    if let Some(url) = endpoint_url.map(str::trim).filter(|u| !u.is_empty()) {
        sqlx::query(
            "INSERT INTO federation_outbox \
               (link_id, peer_id, endpoint_url, remote_tenant, payload_raw, created_at) \
             VALUES ($1, $2, $3, $4, $5, clock_timestamp())",
        )
        .bind(link_id)
        .bind(peer_id)
        .bind(url)
        .bind(remote_tenant)
        .bind(payload_raw)
        .execute(&mut **tx)
        .await?;
    }
    Ok(link_id)
}

/// Queues the new status for each partner the case was pushed to. The envelope repeats what was
/// agreed to be sent when it was federated, with the new status and no note or comment.
pub(super) async fn queue_status(tx: &mut db::Tx, case_id: uuid::Uuid, status: &str) -> Result<()> {
    let links: Vec<(uuid::Uuid, uuid::Uuid, String, String, String)> = sqlx::query_as(
        "SELECT l.id, p.id, p.endpoint_url, l.remote_tenant, o.payload_raw \
         FROM federated_links l JOIN federation_peers p ON p.id = l.peer_id \
         JOIN LATERAL (SELECT payload_raw FROM federation_outbox WHERE link_id = l.id \
                       ORDER BY created_at DESC LIMIT 1) o ON true \
         WHERE l.case_id = $1 AND l.direction = 'outbound' AND p.active AND p.endpoint_url <> ''",
    )
    .bind(case_id)
    .fetch_all(&mut **tx)
    .await?;
    for (link_id, peer_id, endpoint_url, remote_tenant, last) in links {
        let mut envelope: FederationEnvelope = serde_json::from_str(&last)?;
        status.clone_into(&mut envelope.status);
        envelope.public_note = None;
        envelope.timestamp = Timestamp::now().as_second();
        // The clock, not the transaction's start, orders envelopes: the case row is locked here.
        sqlx::query(
            "INSERT INTO federation_outbox \
               (link_id, peer_id, endpoint_url, remote_tenant, payload_raw, created_at) \
             VALUES ($1, $2, $3, $4, $5, clock_timestamp())",
        )
        .bind(link_id)
        .bind(peer_id)
        .bind(endpoint_url)
        .bind(remote_tenant)
        .bind(serde_json::to_string(&envelope)?)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

async fn federate_case(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
    Json(input): Json<FederateInput>,
) -> Result<Response> {
    if !matches!(input.mode.as_str(), "co_own" | "warm_transfer" | "child") {
        return invalid("mode must be co_own, warm_transfer or child");
    }
    let case_id = parse_id(&case)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (case_row, access) = cases::load(&mut tx, &caller, case_id, true).await?;
    if access != Access::Agent {
        return forbidden("only the owning department may federate a case");
    }
    let restricted = case_row["restricted"].as_bool().unwrap_or(false);
    if restricted && !input.confirm_restricted {
        return invalid("restricted cases require confirm_restricted: true to federate");
    }

    let peer: Option<(uuid::Uuid, String, String, Option<String>, String)> = sqlx::query_as(
        "SELECT id, peer_key, remote_tenant, endpoint_url, secret \
         FROM federation_peers WHERE peer_key = $1 AND active",
    )
    .bind(&input.peer_key)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((peer_id, peer_key, remote_tenant, endpoint_url, secret)) = peer else {
        return invalid(format!("no active federation peer '{}'", input.peer_key));
    };

    let now = Timestamp::now().as_second();
    let envelope = build_federation_envelope(
        &mut tx,
        &caller,
        case_id,
        &case_row,
        &input.mode,
        input.note.as_deref(),
        now,
    )
    .await?;
    let secret = crate::secrets::open(&secret, &format!("{}:federation", caller.tenant))?;
    let payload_raw = serde_json::to_string(&envelope)?;
    let signature = sign_envelope(&secret, now, payload_raw.as_bytes())?;

    // Handing a case over leaves it waiting on the partner: a status change like any other. It is
    // made first, so that a partner already linked hears of the status before the handover itself.
    if input.mode == "warm_transfer" && matches!(envelope.status.as_str(), "new" | "in_progress") {
        cases::set_status(&mut tx, case_id, Status::Waiting, &caller.sub).await?;
    }

    let link_id = record_outbound_link(
        &mut tx,
        case_id,
        peer_id,
        &remote_tenant,
        endpoint_url.as_deref(),
        &envelope,
        &payload_raw,
    )
    .await?;

    audit::record(
        &mut tx,
        &caller.sub,
        "case.federated",
        &case_id.to_string(),
        json!({
            "peer_key": peer_key,
            "remote_tenant": remote_tenant,
            "mode": input.mode,
            "link_id": link_id,
            "restricted_confirmed": restricted,
        }),
    )
    .await?;
    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "link_id": link_id,
            "peer_key": peer_key,
            "remote_tenant": remote_tenant,
            "endpoint_url": endpoint_url,
            "mode": input.mode,
            "headers": {
                "X-ESM-Tenant": remote_tenant,
                "X-ESM-Peer": caller.tenant,
                "X-ESM-Federation-Timestamp": now.to_string(),
                "X-ESM-Federation-Signature": signature,
            },
            "payload_raw": payload_raw,
            "envelope": envelope,
        })),
    )
        .into_response())
}

async fn sync_existing_inbound(
    mut tx: db::Tx,
    peer_key: &str,
    actor: &str,
    link_id: uuid::Uuid,
    case_id: uuid::Uuid,
    case_number: i64,
    envelope: &FederationEnvelope,
) -> Result<Response> {
    sqlx::query(
        "UPDATE federated_links SET remote_status = $2, remote_case_number = $3, \
         mode = $4, last_synced_at = now() WHERE id = $1",
    )
    .bind(link_id)
    .bind(&envelope.status)
    .bind(envelope.source_case_number)
    .bind(&envelope.mode)
    .execute(&mut *tx)
    .await?;

    if let Some(note) = envelope
        .public_note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        sqlx::query(
            "INSERT INTO comments (case_id, author, body, internal) VALUES ($1, $2, $3, false)",
        )
        .bind(case_id)
        .bind(actor)
        .bind(format!("[Federated update from {peer_key}]: {note}"))
        .execute(&mut *tx)
        .await?;
    }

    audit::record(
        &mut tx,
        actor,
        "case.federation.synced",
        &case_id.to_string(),
        json!({
            "peer_key": peer_key,
            "remote_tenant": envelope.source_tenant,
            "remote_case_id": envelope.source_case_id,
            "remote_status": envelope.status,
        }),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({
        "action": "updated",
        "link_id": link_id,
        "case_id": case_id,
        "case_number": case_number,
    }))
}

async fn create_inbound_case(
    mut tx: db::Tx,
    peer_id: uuid::Uuid,
    peer_key: &str,
    actor: &str,
    default_catalogue_key: String,
    envelope: &FederationEnvelope,
) -> Result<Response> {
    let description = match envelope
        .public_note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(note) if !envelope.description.is_empty() => format!(
            "{}\n\n[Federated note from {peer_key}]: {note}",
            envelope.description
        ),
        Some(note) => format!("[Federated note from {peer_key}]: {note}"),
        None => envelope.description.clone(),
    };

    let request = cases::Request {
        catalogue_key: default_catalogue_key,
        subject: envelope.subject.clone(),
        description,
        form: Map::new(),
        language: Some(envelope.language.clone()),
    };
    let (case_id, case_number) = cases::create(&mut tx, actor, actor, "api", request).await?;

    let link_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO federated_links \
         (case_id, peer_id, direction, mode, remote_tenant, remote_case_id, remote_case_number, remote_status) \
         VALUES ($1, $2, 'inbound', $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(case_id)
    .bind(peer_id)
    .bind(&envelope.mode)
    .bind(&envelope.source_tenant)
    .bind(&envelope.source_case_id)
    .bind(envelope.source_case_number)
    .bind(&envelope.status)
    .fetch_one(&mut *tx)
    .await?;

    audit::record(
        &mut tx,
        actor,
        "case.federation.received",
        &case_id.to_string(),
        json!({
            "peer_key": peer_key,
            "remote_tenant": envelope.source_tenant,
            "remote_case_id": envelope.source_case_id,
            "mode": envelope.mode,
            "link_id": link_id,
        }),
    )
    .await?;
    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "action": "created",
            "link_id": link_id,
            "case_id": case_id,
            "case_number": case_number,
        })),
    )
        .into_response())
}

/// Receives a signed cross-entity federation envelope.
///
/// Runs strictly inside `db::begin(&ctx.db, tenant)` under forced PostgreSQL RLS — never bypassing
/// row-level security. Authenticates via per-tenant peer HMAC-SHA256 signature and timestamp freshness.
async fn inbound(
    State(ctx): State<AppContext>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response> {
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map_or_default(str::trim)
    };
    let tenant = header("x-esm-tenant");
    let peer_key = header("x-esm-peer");
    let timestamp = header("x-esm-federation-timestamp");
    let signature = header("x-esm-federation-signature");

    let unauthorized = || {
        Err(Error::CustomError(
            StatusCode::UNAUTHORIZED,
            ErrorDetail::new("unauthorized", "bad federation signature"),
        ))
    };

    if !axa::paseto::is_tenant_id(tenant) || !valid_peer_key(peer_key) {
        return unauthorized();
    }

    let mut tx = db::begin(&ctx.db, tenant).await?;
    let peer: Option<(uuid::Uuid, String, String, String)> = sqlx::query_as(
        "SELECT id, remote_tenant, default_catalogue_key, secret \
         FROM federation_peers WHERE peer_key = $1 AND active",
    )
    .bind(peer_key)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((peer_id, expected_remote_tenant, default_catalogue_key, secret)) = peer else {
        return unauthorized();
    };

    let secret = crate::secrets::open(&secret, &format!("{tenant}:federation"))?;
    let now = Timestamp::now().as_second();
    if !verify_envelope(&secret, timestamp, &body, signature, now) {
        return unauthorized();
    }

    let envelope: FederationEnvelope = serde_json::from_slice(&body).map_err(|_| {
        Error::CustomError(
            StatusCode::UNPROCESSABLE_ENTITY,
            ErrorDetail::new("invalid", "malformed federation envelope"),
        )
    })?;
    if envelope.protocol != "esm-federation-v1"
        || !matches!(envelope.mode.as_str(), "co_own" | "warm_transfer" | "child")
        || envelope.source_tenant != expected_remote_tenant
        || envelope.source_case_id.trim().is_empty()
    {
        return invalid("invalid federation envelope fields");
    }

    let actor = format!("federation:{peer_key}");
    let existing: Option<(uuid::Uuid, uuid::Uuid, i64)> = sqlx::query_as(
        "SELECT l.id, c.id, c.number FROM federated_links l \
         JOIN cases c ON c.id = l.case_id \
         WHERE l.peer_id = $1 AND l.remote_case_id = $2",
    )
    .bind(peer_id)
    .bind(&envelope.source_case_id)
    .fetch_optional(&mut *tx)
    .await?;

    if let Some((link_id, case_id, case_number)) = existing {
        sync_existing_inbound(
            tx,
            peer_key,
            &actor,
            link_id,
            case_id,
            case_number,
            &envelope,
        )
        .await
    } else {
        create_inbound_case(
            tx,
            peer_id,
            peer_key,
            &actor,
            default_catalogue_key,
            &envelope,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn federation_signature_verifies_fresh_and_rejects_tampering() {
        let secret = "super-secret-federation-key-1234";
        let body = br#"{"protocol":"esm-federation-v1"}"#;
        let sig = sign_envelope(secret, 1000, body).unwrap();
        assert!(verify_envelope(secret, "1000", body, &sig, 1100));
        assert!(!verify_envelope(secret, "1000", body, &sig, 1400));
        assert!(!verify_envelope(
            "wrong-secret-key-1234",
            "1000",
            body,
            &sig,
            1100
        ));
        assert!(!verify_envelope(
            secret,
            "1000",
            br#"{"tampered":true}"#,
            &sig,
            1100
        ));
        assert!(!verify_envelope(secret, "1000", body, "v1=not-hex", 1100));
    }
}
