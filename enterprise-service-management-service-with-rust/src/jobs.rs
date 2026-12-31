//! Background work: SLA escalation, retention and webhook delivery. Safe to run on every replica (spec §8.3).

use std::time::Duration;

use axa::{Result, webhooks::Signer};
use enterprise_service_management_domain::sla::{Standing, standing};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{audit, db};

const EVERY: Duration = Duration::from_secs(30);

/// Runs the jobs for every tenant until aborted.
#[must_use]
pub fn spawn(pool: PgPool, production: bool) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(EVERY);
        loop {
            tick.tick().await;
            let tenants: Vec<String> = match sqlx::query_scalar("SELECT id FROM tenants")
                .fetch_all(&pool)
                .await
            {
                Ok(t) => t,
                Err(error) => {
                    tracing::warn!(%error, "jobs: cannot list tenants");
                    continue;
                }
            };
            for tenant in tenants {
                if let Err(error) = escalate(&pool, &tenant, Timestamp::now()).await {
                    tracing::warn!(%tenant, %error, "sla sweep failed");
                }
                if let Err(error) = expire_requests(&pool, &tenant).await {
                    tracing::warn!(%tenant, %error, "request cleanup failed");
                }
                if let Err(error) = expire_cases(&pool, &tenant).await {
                    tracing::warn!(%tenant, %error, "case retention sweep failed");
                }
                if let Err(error) =
                    crate::routes::schedules::run_due(&pool, &tenant, Timestamp::now()).await
                {
                    tracing::warn!(%tenant, %error, "scheduled request sweep failed");
                }
                if let Err(error) = deliver(&pool, &tenant, production).await {
                    tracing::warn!(%tenant, %error, "webhook delivery failed");
                }
                if let Err(error) = deliver_connector_runs(&pool, &tenant, production).await {
                    tracing::warn!(%tenant, %error, "connector delivery failed");
                }
                if let Err(error) = deliver_federation_events(&pool, &tenant, production).await {
                    tracing::warn!(%tenant, %error, "federation delivery failed");
                }
            }
            if let Err(error) = crate::mail_worker::tick(&pool, production).await {
                tracing::warn!(%error, "graph mail worker cycle failed");
            }
        }
    })
}

/// Queues an event for every webhook subscribed to `kind`. The payload carries ids, never content.
///
/// # Errors
///
/// When the database refuses.
pub async fn publish(tx: &mut db::Tx, kind: &str, payload: &Value) -> Result<()> {
    sqlx::query("INSERT INTO outbox (webhook_id, kind, payload) SELECT id, $1, $2 FROM webhooks WHERE events ? $1")
        .bind(kind)
        .bind(payload)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Records each warning or breach once. Gives how many were new.
///
/// # Errors
///
/// When the database refuses.
pub async fn escalate(pool: &PgPool, tenant: &str, now: Timestamp) -> Result<usize> {
    let mut tx = db::begin(pool, tenant).await?;
    let cases: Vec<Value> = db::rows(
        &mut tx,
        "SELECT to_jsonb(c) || jsonb_build_object('warn_percent', coalesce(p.warn_percent, dp.warn_percent, 80)) FROM cases c \
         LEFT JOIN sla_policies p ON p.department_id = c.department_id AND p.priority = c.priority \
         LEFT JOIN default_sla_policies dp ON dp.priority = c.priority \
         WHERE c.status IN ('new', 'in_progress') AND (c.response_due IS NOT NULL OR c.resolve_due IS NOT NULL)",
        &[],
    )
    .await?;
    let mut new = 0;
    for case in cases {
        let at = |key: &str| case[key].as_str().and_then(|s| s.parse::<Timestamp>().ok());
        let (Some(id), Some(created)) = (case["id"].as_str(), at("created_at")) else {
            continue;
        };
        let warn = case["warn_percent"]
            .as_u64()
            .and_then(|w| u8::try_from(w).ok())
            .unwrap_or(80);
        for (target, due, met) in [
            ("response", at("response_due"), at("first_response_at")),
            ("resolve", at("resolve_due"), at("resolved_at")),
        ] {
            let Some(due) = due else { continue };
            if met.is_some() {
                continue;
            }
            // Time spent waiting counts neither as gone nor as part of the target.
            let paused = SignedDuration::from_secs(case["paused_seconds"].as_i64().unwrap_or(0));
            let from = created.checked_add(paused).unwrap_or(created);
            let level = match standing(from, due, now, warn) {
                Standing::Within => continue,
                Standing::Warning => "warning",
                Standing::Breached => "breach",
            };
            let inserted = sqlx::query(
                "INSERT INTO escalations (case_id, target, level) VALUES ($1::uuid, $2, $3) ON CONFLICT DO NOTHING",
            )
            .bind(id)
            .bind(target)
            .bind(level)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            if inserted == 1 {
                new += 1;
                let detail = json!({"case_id": id, "target": target, "level": level});
                audit::record(&mut tx, "system", "sla.escalated", id, detail.clone()).await?;
                publish(&mut tx, "sla.escalated", &detail).await?;
            }
        }
    }
    tx.commit().await?;
    Ok(new)
}

/// Delivers due events, signed to the Standard Webhooks scheme. A claimed event is not offered again
/// until its back-off passes, so replicas do not send it twice at once; delivery is at least once.
///
/// # Errors
///
/// When the database or HTTP client builder fails.
pub async fn deliver(pool: &PgPool, tenant: &str, production: bool) -> Result<()> {
    // Refuses private, loopback and metadata addresses (server-side request forgery).
    let client = axa::http_client::Client::builder()
        .https_only(production)
        .max_redirects(0)
        .build()
        .map_err(axa::Error::wrap)?;
    deliver_with(pool, tenant, &client).await
}

/// Attempts before a webhook event is given up. The claim query below says the same.
const WEBHOOK_ATTEMPTS: i64 = 10;

/// [`deliver`] over a caller's client. Tests give one allowed to reach a loopback stand-in.
///
/// # Errors
///
/// When the database refuses.
pub async fn deliver_with(
    pool: &PgPool,
    tenant: &str,
    client: &axa::http_client::Client,
) -> Result<()> {
    let mut tx = db::begin(pool, tenant).await?;
    let due: Vec<Value> = db::rows(
        &mut tx,
        "WITH claimed AS (UPDATE outbox SET attempts = attempts + 1, \
           next_attempt_at = now() + make_interval(mins => least(attempts + 1, 60)) \
         WHERE id IN (SELECT id FROM outbox WHERE delivered_at IS NULL AND attempts < 10 AND next_attempt_at <= now() \
                      ORDER BY next_attempt_at LIMIT 20 FOR UPDATE SKIP LOCKED) RETURNING *) \
         SELECT jsonb_build_object('id', c.id, 'kind', c.kind, 'payload', c.payload, 'url', w.url, 'secret', w.secret, \
                                   'webhook_id', w.id, 'attempts', c.attempts) \
         FROM claimed c JOIN webhooks w ON w.id = c.webhook_id",
        &[],
    )
    .await?;
    tx.commit().await?;
    for event in due {
        let text = |k: &str| event[k].as_str().unwrap_or_default().to_string();
        let id = text("id");
        let body = json!({"type": text("kind"), "data": event["payload"]}).to_string();
        let sent = async {
            let secret = crate::secrets::open(&text("secret"), &format!("{tenant}:webhook"))?;
            let signer = Signer::new(secret.parse()?);
            let headers = signer.headers_now(&id, body.as_bytes())?;
            let response = client
                .post(&text("url"))?
                .headers(headers)
                .header("content-type", "application/json")
                .body(body.clone())
                .send()
                .await?;
            response.error_for_status()?;
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
        }
        .await;
        match sent {
            Ok(()) => {
                let mut tx = db::begin(pool, tenant).await?;
                sqlx::query("UPDATE outbox SET delivered_at = now() WHERE id = $1::uuid")
                    .bind(&id)
                    .execute(&mut *tx)
                    .await?;
                tx.commit().await?;
            }
            Err(error) => {
                tracing::warn!(event = %id, %error, "webhook not delivered");
                if event["attempts"].as_i64() >= Some(WEBHOOK_ATTEMPTS) {
                    let mut tx = db::begin(pool, tenant).await?;
                    audit::record(
                        &mut tx,
                        "system",
                        "webhook.delivery_failed",
                        &text("webhook_id"),
                        json!({"outbox_id": id, "kind": text("kind"), "attempts": event["attempts"]}),
                    )
                    .await?;
                    tx.commit().await?;
                }
            }
        }
    }
    Ok(())
}

/// One claimed outbound connector delivery envelope ready to POST.
#[derive(Debug, Clone)]
pub struct ConnectorDelivery {
    /// Run UUID.
    pub id: uuid::Uuid,
    /// Connector key.
    pub connector_key: String,
    /// Destination URL.
    pub endpoint_url: String,
    /// Idempotency key echoed in `Idempotency-Key`.
    pub idempotency_key: String,
    /// Signing timestamp (`X-ESM-Timestamp`).
    pub timestamp_secs: i64,
    /// `v1=<hex>` HMAC-SHA256 signature (`X-ESM-Signature`).
    pub signature: String,
    /// Exact JSON body signed by `signature`.
    pub body: String,
    /// Delivery attempt count after claiming.
    pub attempts: i32,
}

/// Delivers queued external connector runs using the SSRF-safe HTTP client.
///
/// # Errors
///
/// When the database or HTTP client builder fails.
pub async fn deliver_connector_runs(
    pool: &PgPool,
    tenant: &str,
    production: bool,
) -> Result<usize> {
    let client = axa::http_client::Client::builder()
        .https_only(production)
        .max_redirects(0)
        .build()
        .map_err(axa::Error::wrap)?;
    let tenant_owned = tenant.to_owned();
    deliver_connector_runs_with(pool, tenant, move |item| {
        let client = client.clone();
        let tenant = tenant_owned.clone();
        async move {
            let response = client
                .post(&item.endpoint_url)?
                .header("content-type", "application/json")
                .header("x-esm-tenant", &tenant)
                .header("x-esm-connector", &item.connector_key)
                .header("x-esm-timestamp", item.timestamp_secs.to_string())
                .header("x-esm-signature", &item.signature)
                .header("idempotency-key", &item.idempotency_key)
                .body(item.body)
                .send()
                .await?;
            response.error_for_status()?;
            Ok(())
        }
    })
    .await
}

/// Claims due `queued` connector runs under forced RLS (`FOR UPDATE SKIP LOCKED`) and dispatches
/// them through `send`. Marks `succeeded` on success, retries up to 5 attempts, then marks `failed`.
///
/// # Errors
///
/// When the database refuses.
pub async fn deliver_connector_runs_with<F, Fut>(
    pool: &PgPool,
    tenant: &str,
    mut send: F,
) -> Result<usize>
where
    F: FnMut(ConnectorDelivery) -> Fut,
    Fut: std::future::Future<
            Output = std::result::Result<(), Box<dyn std::error::Error + Send + Sync>>,
        >,
{
    #[derive(sqlx::FromRow)]
    struct Row {
        id: uuid::Uuid,
        connector_key: String,
        endpoint_url: String,
        idempotency_key: String,
        timestamp_secs: i64,
        signature: String,
        body: String,
        attempts: i32,
    }
    let mut tx = db::begin(pool, tenant).await?;
    let due: Vec<Row> = sqlx::query_as(
        "WITH claimed AS ( \
           UPDATE connector_runs \
           SET attempts = attempts + 1, \
               next_attempt_at = now() + make_interval(mins => least(attempts + 1, 30)) \
           WHERE id IN ( \
             SELECT r.id FROM connector_runs r JOIN connectors c ON c.id = r.connector_id \
             WHERE r.status = 'queued' AND c.active AND r.attempts <= 5 AND r.next_attempt_at <= now() \
             ORDER BY r.next_attempt_at LIMIT 20 FOR UPDATE OF r SKIP LOCKED \
           ) RETURNING * \
         ) \
         SELECT cl.id, c.key AS connector_key, c.endpoint_url, cl.idempotency_key, \
                cl.timestamp_secs, cl.signature, cl.body, cl.attempts \
         FROM claimed cl JOIN connectors c ON c.id = cl.connector_id",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    let mut delivered = 0_usize;
    for row in due {
        let id = row.id;
        let key = row.connector_key.clone();
        let attempts = row.attempts;
        let outcome = send(ConnectorDelivery {
            id,
            connector_key: row.connector_key,
            endpoint_url: row.endpoint_url,
            idempotency_key: row.idempotency_key,
            timestamp_secs: row.timestamp_secs,
            signature: row.signature,
            body: row.body,
            attempts,
        })
        .await;
        match outcome {
            Ok(()) => {
                let mut tx = db::begin(pool, tenant).await?;
                sqlx::query(
                    "UPDATE connector_runs SET status = 'succeeded', delivered_at = now() WHERE id = $1",
                )
                .bind(id)
                .execute(&mut *tx)
                .await?;
                audit::record(
                    &mut tx,
                    "system",
                    "connector.run_succeeded",
                    &id.to_string(),
                    json!({"connector_key": key}),
                )
                .await?;
                tx.commit().await?;
                delivered += 1;
            }
            Err(error) => {
                tracing::warn!(run = %id, connector = %key, %error, "connector run delivery failed");
                if attempts >= 5 {
                    let mut tx = db::begin(pool, tenant).await?;
                    sqlx::query("UPDATE connector_runs SET status = 'failed' WHERE id = $1")
                        .bind(id)
                        .execute(&mut *tx)
                        .await?;
                    audit::record(
                        &mut tx,
                        "system",
                        "connector.run_failed",
                        &id.to_string(),
                        json!({"connector_key": key, "attempts": attempts}),
                    )
                    .await?;
                    tx.commit().await?;
                }
            }
        }
    }
    Ok(delivered)
}

/// One claimed outbound federation envelope ready to POST to a partner ESM peer.
#[derive(Debug, Clone)]
pub struct FederationDelivery {
    /// Outbox row UUID.
    pub id: uuid::Uuid,
    /// Local `federated_links.id` updated on acknowledgement.
    pub link_id: uuid::Uuid,
    /// Partner `peer_key`.
    pub peer_key: String,
    /// Target tenant header (`X-ESM-Tenant`).
    pub remote_tenant: String,
    /// Source tenant header (`X-ESM-Peer`).
    pub source_tenant: String,
    /// Target endpoint URL.
    pub endpoint_url: String,
    /// Fresh signing timestamp (`X-ESM-Federation-Timestamp`).
    pub timestamp_secs: i64,
    /// Fresh `v1=<hex>` HMAC-SHA256 signature (`X-ESM-Federation-Signature`).
    pub signature: String,
    /// Canonical JSON body signed by `signature`.
    pub body: String,
    /// Attempt count after claiming.
    pub attempts: i32,
}

/// Optional remote case metadata returned by the partner peer on `2xx`.
#[derive(Debug, Default, Clone)]
pub struct FederationAck {
    /// Remote case UUID if returned.
    pub case_id: Option<String>,
    /// Remote case number if returned.
    pub case_number: Option<i64>,
}

/// Delivers queued federation envelopes using the SSRF-safe HTTP client.
///
/// # Errors
///
/// When the database or HTTP client builder fails.
pub async fn deliver_federation_events(
    pool: &PgPool,
    tenant: &str,
    production: bool,
) -> Result<usize> {
    let client = axa::http_client::Client::builder()
        .https_only(production)
        .max_redirects(0)
        .build()
        .map_err(axa::Error::wrap)?;
    deliver_federation_events_with(pool, tenant, move |item| {
        let client = client.clone();
        async move {
            let response = client
                .post(&item.endpoint_url)?
                .header("content-type", "application/json")
                .header("x-esm-tenant", &item.remote_tenant)
                .header("x-esm-peer", &item.source_tenant)
                .header(
                    "x-esm-federation-timestamp",
                    item.timestamp_secs.to_string(),
                )
                .header("x-esm-federation-signature", &item.signature)
                .body(item.body)
                .send()
                .await?;
            let ok = response.error_for_status()?;
            let parsed: Value = ok.json().await.unwrap_or_default();
            Ok(FederationAck {
                case_id: parsed["case_id"].as_str().map(ToOwned::to_owned),
                case_number: parsed["case_number"].as_i64(),
            })
        }
    })
    .await
}

async fn record_federation_outcome(
    pool: &PgPool,
    tenant: &str,
    id: uuid::Uuid,
    link_id: uuid::Uuid,
    peer_key: &str,
    attempts: i32,
    outcome: std::result::Result<FederationAck, Box<dyn std::error::Error + Send + Sync>>,
) -> Result<bool> {
    match outcome {
        Ok(ack) => {
            let mut tx = db::begin(pool, tenant).await?;
            sqlx::query(
                "UPDATE federation_outbox SET status = 'delivered', delivered_at = now() WHERE id = $1",
            )
            .bind(id)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE federated_links \
                 SET remote_case_number = coalesce($2, remote_case_number), \
                     last_synced_at = now() \
                 WHERE id = $1",
            )
            .bind(link_id)
            .bind(ack.case_number)
            .execute(&mut *tx)
            .await?;
            audit::record(
                &mut tx,
                "system",
                "federation.delivered",
                &link_id.to_string(),
                json!({"outbox_id": id, "peer_key": peer_key, "remote_case_id": ack.case_id}),
            )
            .await?;
            tx.commit().await?;
            Ok(true)
        }
        Err(error) => {
            tracing::warn!(outbox = %id, peer = %peer_key, %error, "federation push failed");
            if attempts >= 5 {
                let mut tx = db::begin(pool, tenant).await?;
                sqlx::query("UPDATE federation_outbox SET status = 'failed' WHERE id = $1")
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
                audit::record(
                    &mut tx,
                    "system",
                    "federation.delivery_failed",
                    &link_id.to_string(),
                    json!({"outbox_id": id, "peer_key": peer_key, "attempts": attempts}),
                )
                .await?;
                tx.commit().await?;
            }
            Ok(false)
        }
    }
}

/// Claims due `queued` federation envelopes under forced RLS (`FOR UPDATE SKIP LOCKED`), re-signs
/// each with a fresh timestamp so backoff retries stay within the 300s freshness window, and
/// dispatches them through `send`.
///
/// # Errors
///
/// When the database refuses.
pub async fn deliver_federation_events_with<F, Fut>(
    pool: &PgPool,
    tenant: &str,
    mut send: F,
) -> Result<usize>
where
    F: FnMut(FederationDelivery) -> Fut,
    Fut: std::future::Future<
            Output = std::result::Result<FederationAck, Box<dyn std::error::Error + Send + Sync>>,
        >,
{
    #[derive(sqlx::FromRow)]
    struct Row {
        id: uuid::Uuid,
        link_id: uuid::Uuid,
        peer_key: String,
        remote_tenant: String,
        endpoint_url: String,
        secret: String,
        payload_raw: String,
        attempts: i32,
    }
    let mut tx = db::begin(pool, tenant).await?;
    let due: Vec<Row> = sqlx::query_as(
        "WITH claimed AS ( \
           UPDATE federation_outbox \
           SET attempts = attempts + 1, \
               next_attempt_at = now() + make_interval(mins => least(attempts + 1, 30)) \
           WHERE id IN ( \
             SELECT o.id FROM federation_outbox o JOIN federation_peers p ON p.id = o.peer_id \
             WHERE o.status = 'queued' AND p.active AND o.attempts < 5 AND o.next_attempt_at <= now() \
               AND NOT EXISTS (SELECT 1 FROM federation_outbox e WHERE e.link_id = o.link_id \
                               AND e.status = 'queued' AND e.created_at < o.created_at) \
             ORDER BY o.next_attempt_at LIMIT 20 FOR UPDATE OF o SKIP LOCKED \
           ) RETURNING * \
         ) \
         SELECT cl.id, cl.link_id, p.peer_key, cl.remote_tenant, cl.endpoint_url, \
                p.secret, cl.payload_raw, cl.attempts \
         FROM claimed cl JOIN federation_peers p ON p.id = cl.peer_id",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    let mut delivered = 0_usize;
    for row in due {
        let now = Timestamp::now().as_second();
        // A peer whose secret cannot be opened fails its own delivery, not everyone's.
        let signed =
            crate::secrets::open(&row.secret, &format!("{tenant}:federation")).and_then(|secret| {
                crate::routes::federation::sign_envelope(&secret, now, row.payload_raw.as_bytes())
            });
        let (id, link_id, peer_key, attempts) =
            (row.id, row.link_id, row.peer_key.clone(), row.attempts);
        let outcome = match signed {
            Ok(signature) => {
                send(FederationDelivery {
                    id,
                    link_id,
                    peer_key: row.peer_key,
                    remote_tenant: row.remote_tenant,
                    source_tenant: tenant.to_owned(),
                    endpoint_url: row.endpoint_url,
                    timestamp_secs: now,
                    signature,
                    body: row.payload_raw,
                    attempts,
                })
                .await
            }
            Err(error) => Err(error.into()),
        };
        if record_federation_outcome(pool, tenant, id, link_id, &peer_key, attempts, outcome)
            .await?
        {
            delivered += 1;
        }
    }
    Ok(delivered)
}

/// Remove expired admission counters and retry receipts. Expiration is also
/// checked on access, so a delayed worker never extends the retry interval.
///
/// # Errors
///
/// When the database refuses.
pub async fn expire_requests(pool: &PgPool, tenant: &str) -> Result<()> {
    let mut tx = db::begin(pool, tenant).await?;
    sqlx::query("DELETE FROM request_windows WHERE resets_at <= statement_timestamp()")
        .execute(&mut *tx)
        .await?;
    let removed =
        sqlx::query("DELETE FROM request_receipts WHERE expires_at <= statement_timestamp()")
            .execute(&mut *tx)
            .await?;
    if removed.rows_affected() > 0 {
        audit::record(
            &mut tx,
            "system",
            "request_receipts.expired",
            tenant,
            json!({}),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Erase at most 50 eligible cases in this tenant and append a record per deletion.
///
/// # Errors
///
/// When the database refuses. The whole batch then rolls back.
pub async fn expire_cases(pool: &PgPool, tenant: &str) -> Result<usize> {
    let mut tx = db::begin_retention(pool, tenant).await?;
    let ids: Vec<uuid::Uuid> = sqlx::query_scalar(
        "SELECT c.id FROM cases c JOIN departments d ON d.id = c.department_id \
         WHERE d.retention_days > 0 AND c.status IN ('closed','cancelled','rejected') \
           AND retention_due(c, d.retention_days) ORDER BY c.number LIMIT 50 FOR UPDATE OF c SKIP LOCKED",
    ).fetch_all(&mut *tx).await?;
    if ids.is_empty() {
        tx.commit().await?;
        return Ok(0);
    }
    // Recheck in a fresh statement after locking. A recent comment may just have committed.
    let erased: Vec<(uuid::Uuid, String)> = sqlx::query_as(
        "DELETE FROM cases c USING departments d WHERE c.id = ANY($1) \
         AND d.id = c.department_id AND retention_due(c, d.retention_days) RETURNING c.id, c.status",
    ).bind(&ids).fetch_all(&mut *tx).await?;
    for (id, status) in &erased {
        audit::record(
            &mut tx,
            "system",
            "case.erased",
            &id.to_string(),
            json!({"status":status, "source":"retention"}),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(erased.len())
}
