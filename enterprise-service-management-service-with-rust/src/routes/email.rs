//! Threaded mail for authenticated gateways (spec §6.3a).

use axa::prelude::*;
use axum::{
    body::Bytes,
    http::{HeaderMap, StatusCode},
};
use enterprise_service_management_domain::email::{self, Mail};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{cases, id as parse_id, invalid};
use crate::{
    audit,
    auth::{Caller, forbidden},
    db,
};

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/api/channels/email")
        .add("/raw", post(receive))
        .add("/replies/claim", post(claim))
        .add("/replies/{id}/delivered", post(delivered))
}

#[derive(Deserialize)]
struct Destination {
    catalogue_key: String,
}

fn require_gateway(caller: &Caller) -> Result<()> {
    if caller.service {
        Ok(())
    } else {
        forbidden("mail gateways only")
    }
}

/// Ingests one raw RFC-5322 email message under forced RLS for either the HTTP mail gateway
/// or the built-in Microsoft Graph mail worker.
pub(crate) async fn ingest_raw(
    pool: &sqlx::PgPool,
    tenant: &str,
    gateway_sub: &str,
    catalogue_key: &str,
    sender: &str,
    bytes: &[u8],
) -> Result<Option<(Uuid, i64)>> {
    let mail = match email::parse(bytes, sender) {
        Ok(Some(mail)) => mail,
        Ok(None) => return Ok(None),
        Err(reason) => return invalid(reason),
    };
    let mut tx = db::begin(pool, tenant).await?;
    // Serialize retries before looking up the receipt, including simultaneous delivery on two replicas.
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended(current_setting('esm.tenant') || ':' || $1, 1))",
    )
    .bind(&mail.id)
    .execute(&mut *tx)
    .await?;
    let users: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, user_name FROM users WHERE lower(email) = $1 AND active LIMIT 2",
    )
    .bind(&mail.sender)
    .fetch_all(&mut *tx)
    .await?;
    let [(user, name)] = users.as_slice() else {
        return forbidden("expected one active sender");
    };
    let gateway = Caller {
        sub: gateway_sub.to_owned(),
        tenant: tenant.to_owned(),
        departments: std::collections::BTreeSet::new(),
        admin: false,
        service: true,
    };
    let destination = Destination {
        catalogue_key: catalogue_key.to_owned(),
    };
    let res = route(&mut tx, &gateway, *user, name, mail, destination).await?;
    tx.commit().await?;
    Ok(Some(res))
}

async fn receive(
    State(ctx): State<AppContext>,
    caller: Caller,
    Query(destination): Query<Destination>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Response> {
    require_gateway(&caller)?;
    let mut senders = headers.get_all("x-esm-sender").iter();
    let sender = senders
        .next()
        .and_then(|s| s.to_str().ok())
        .unwrap_or_default();
    if senders.next().is_some() {
        return invalid("expected one verified sender");
    }
    match ingest_raw(
        &ctx.db,
        &caller.tenant,
        &caller.sub,
        &destination.catalogue_key,
        sender,
        &bytes,
    )
    .await?
    {
        Some((case, number)) => format::json(json!({"id": case, "number": number})),
        None => Ok(StatusCode::NO_CONTENT.into_response()),
    }
}

/// Resolve mail as the requester alone. A gateway's own departments never confer access.
async fn route(
    tx: &mut db::Tx,
    gateway: &Caller,
    user: Uuid,
    name: &str,
    mail: Mail,
    destination: Destination,
) -> Result<(Uuid, i64)> {
    let requester = Caller {
        sub: name.to_owned(),
        tenant: gateway.tenant.clone(),
        departments: std::collections::BTreeSet::new(),
        admin: false,
        service: false,
    };
    let existing: Option<(Uuid, bool)> = sqlx::query_as(
        "SELECT case_id, gateway = $2 AND mailbox = $3 AND user_id = $4 AND outbound_comment IS NULL \
         FROM case_mail WHERE message_id = $1",
    )
    .bind(&mail.id)
    .bind(&gateway.sub)
    .bind(&mail.sender)
    .bind(user)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some((case, matches)) = existing {
        if !matches {
            return Err(Error::NotFound);
        }
        let number = cases::mail_case(tx, &requester, case, None).await?;
        return Ok((case, number));
    }
    // Check after looking up the receipt, so an erasure between statements cannot
    // make a replay appear to be a fresh request.
    let erased: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM erased_mail WHERE fingerprint = sha256(convert_to($1, 'UTF8')))",
    )
    .bind(&mail.id)
    .fetch_one(&mut **tx)
    .await?;
    if erased {
        return Err(Error::NotFound);
    }
    let (case, number) = if mail.parents.is_empty() {
        let request = cases::Request {
            catalogue_key: destination.catalogue_key,
            subject: mail.subject,
            description: mail.body,
            form: serde_json::Map::new(),
            language: None,
        };
        cases::create(tx, name, &gateway.sub, "email", request).await?
    } else {
        // Resolve live and erased parents in one snapshot. An erased parent must
        // never look like an unknown hop on the way to a different live case.
        let threads: Vec<(Uuid, bool)> = sqlx::query_as(
            "SELECT DISTINCT case_id, gateway = $2 AND mailbox = $3 AND user_id = $4 \
             FROM case_mail WHERE message_id = ANY($1) AND NOT EXISTS ( \
               SELECT 1 FROM unnest($1::text[]) AS ids(message_id) JOIN erased_mail e \
                 ON e.fingerprint = sha256(convert_to(ids.message_id, 'UTF8')))",
        )
        .bind(&mail.parents)
        .bind(&gateway.sub)
        .bind(&mail.sender)
        .bind(user)
        .fetch_all(&mut **tx)
        .await?;
        let [(case, true)] = threads.as_slice() else {
            return Err(Error::NotFound);
        };
        let number =
            cases::mail_case(tx, &requester, *case, Some((&gateway.sub, &mail.body))).await?;
        (*case, number)
    };
    sqlx::query(
        "INSERT INTO case_mail (case_id, message_id, gateway, mailbox, user_id) VALUES ($1,$2,$3,$4,$5)",
    )
    .bind(case)
    .bind(mail.id)
    .bind(&gateway.sub)
    .bind(mail.sender)
    .bind(user)
    .execute(&mut **tx)
    .await?;
    Ok((case, number))
}

/// Called only after the owning agent has added a public comment. Bind the reply to the
/// original gateway and mailbox, ignoring any Reply-To or address supplied by the agent.
pub(super) async fn queue(tx: &mut db::Tx, case: Uuid, comment: Uuid, actor: &str) -> Result<()> {
    let message_id = format!("{}@esm.invalid", Uuid::new_v4());
    let queued: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO case_mail (case_id, gateway, mailbox, user_id, message_id, outbound_comment, in_reply_to) \
         SELECT case_id, gateway, mailbox, user_id, $2, $3, message_id FROM case_mail \
         WHERE case_id = $1 AND outbound_comment IS NULL ORDER BY created_at DESC, id LIMIT 1 RETURNING id",
    )
    .bind(case)
    .bind(message_id)
    .bind(comment)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(id) = queued else {
        return invalid("this case has no email conversation");
    };
    audit::record(
        tx,
        actor,
        "email.queued",
        &id.to_string(),
        json!({"case_id":case,"comment_id":comment}),
    )
    .await
}

/// Claims the next due outbound email reply for `gateway_sub` under forced RLS.
pub(crate) async fn claim_next(
    pool: &sqlx::PgPool,
    tenant: &str,
    gateway_sub: &str,
) -> Result<Option<Value>> {
    let mut tx = db::begin(pool, tenant).await?;
    let next: Option<(Uuid, Value)> = sqlx::query_as(
        "SELECT m.id, jsonb_build_object('id',m.id,'to',m.mailbox,'body',c.body, \
           'message_id',m.message_id,'in_reply_to',m.in_reply_to) \
         FROM case_mail m JOIN comments c ON c.id = m.outbound_comment AND c.case_id = m.case_id \
         JOIN users u ON u.id = m.user_id AND lower(u.email) = m.mailbox AND u.active \
         WHERE m.gateway = $1 AND NOT c.internal AND m.delivered_at IS NULL AND m.failed_at IS NULL \
           AND (m.claimed_until IS NULL OR m.claimed_until <= now()) \
           AND NOT EXISTS (SELECT 1 FROM users other WHERE lower(other.email) = m.mailbox AND other.active AND other.id <> u.id) \
         ORDER BY m.created_at,m.id LIMIT 1 FOR UPDATE OF m SKIP LOCKED",
    )
    .bind(gateway_sub)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((id, reply)) = next else {
        return Ok(None);
    };
    sqlx::query("UPDATE case_mail SET claimed_until = now() + interval '5 minutes' WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        gateway_sub,
        "email.claimed",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(Some(reply))
}

/// Marks a claimed outbound email reply as delivered under forced RLS.
pub(crate) async fn mark_delivered(
    pool: &sqlx::PgPool,
    tenant: &str,
    gateway_sub: &str,
    id: Uuid,
) -> Result<()> {
    let mut tx = db::begin(pool, tenant).await?;
    let changed = sqlx::query(
        "UPDATE case_mail SET delivered_at = now() WHERE id = $1 AND gateway = $2 \
         AND claimed_until IS NOT NULL AND delivered_at IS NULL",
    )
    .bind(id)
    .bind(gateway_sub)
    .execute(&mut *tx)
    .await?;
    if changed.rows_affected() == 0 {
        return Err(Error::NotFound);
    }
    audit::record(
        &mut tx,
        gateway_sub,
        "email.delivered",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Whether the catalogue item that new mail opens is there to be used.
pub(crate) async fn intake_open(
    pool: &sqlx::PgPool,
    tenant: &str,
    catalogue_key: &str,
) -> Result<bool> {
    let mut tx = db::begin(pool, tenant).await?;
    let open = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM catalogue_items WHERE key = $1 AND active)",
    )
    .bind(catalogue_key)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(open)
}

/// Sends of one reply refused before it is given up.
const SEND_ATTEMPTS: i32 = 5;

/// Counts one refused send of a claimed reply. After [`SEND_ATTEMPTS`] the reply is marked failed,
/// audited, and not offered again.
pub(crate) async fn mark_refused(
    pool: &sqlx::PgPool,
    tenant: &str,
    gateway_sub: &str,
    id: Uuid,
) -> Result<()> {
    let mut tx = db::begin(pool, tenant).await?;
    let failures: Option<(i32, Uuid)> = sqlx::query_as(
        "UPDATE case_mail SET send_failures = send_failures + 1, \
           failed_at = CASE WHEN send_failures + 1 >= $3 THEN now() END \
         WHERE id = $1 AND gateway = $2 AND delivered_at IS NULL AND failed_at IS NULL \
         RETURNING send_failures, case_id",
    )
    .bind(id)
    .bind(gateway_sub)
    .bind(SEND_ATTEMPTS)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((attempts, case)) = failures
        && attempts >= SEND_ATTEMPTS
    {
        audit::record(
            &mut tx,
            gateway_sub,
            "email.delivery_failed",
            &id.to_string(),
            json!({"case_id": case, "attempts": attempts}),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Only the selected public comment leaves the service. Recheck the directory on each delivery.
async fn claim(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    require_gateway(&caller)?;
    match claim_next(&ctx.db, &caller.tenant, &caller.sub).await? {
        Some(reply) => format::json(reply),
        None => Ok(StatusCode::NO_CONTENT.into_response()),
    }
}

async fn delivered(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Response> {
    require_gateway(&caller)?;
    let id = parse_id(&id)?;
    mark_delivered(&ctx.db, &caller.tenant, &caller.sub, id).await?;
    format::empty_json()
}
