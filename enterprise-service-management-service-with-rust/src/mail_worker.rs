//! Built-in opt-in Microsoft Graph API mail worker reusing `domain::email` and `routes::email`
//! threading, erasure protection, and `FOR UPDATE SKIP LOCKED` outbound reply delivery.
//!
//! Off unless `ESM_GRAPH_TENANT`, `ESM_GRAPH_MAILBOX`, `ESM_GRAPH_CATALOGUE_KEY`, and
//! `ESM_GRAPH_TOKEN` (or `ESM_GRAPH_TOKEN_FILE`) are configured.

use axa::Result;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// Configuration for polling one Microsoft Graph shared mailbox and dispatching replies.
#[derive(Debug, Clone)]
pub struct GraphMailConfig {
    /// Target ESM tenant id.
    pub tenant: String,
    /// Shared mailbox address (e.g. `servicedesk@example.gov.uk`).
    pub mailbox: String,
    /// Default catalogue key for new email threads.
    pub catalogue_key: String,
    /// Logical gateway principal recorded on `case_mail.gateway`.
    pub gateway_id: String,
    /// Microsoft Graph base URL (defaults to `https://graph.microsoft.com/v1.0`).
    pub api_base: String,
    /// Bearer access token for Microsoft Graph (`Mail.ReadWrite` + `Mail.Send`).
    pub bearer_token: String,
}

impl GraphMailConfig {
    /// Loads configuration from environment variables, returning `None` when disabled.
    #[must_use]
    pub fn from_env() -> Option<Self> {
        let get = |k: &str| {
            std::env::var(k)
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        let tenant = get("ESM_GRAPH_TENANT")?;
        let mailbox = get("ESM_GRAPH_MAILBOX")?;
        let catalogue_key = get("ESM_GRAPH_CATALOGUE_KEY")?;
        let bearer_token = get("ESM_GRAPH_TOKEN").or_else(|| {
            let path = get("ESM_GRAPH_TOKEN_FILE")?;
            std::fs::read_to_string(path)
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        })?;
        let gateway_id = get("ESM_GRAPH_GATEWAY_ID").unwrap_or_else(|| "graph-worker".to_owned());
        let api_base = get("ESM_GRAPH_API_BASE")
            .unwrap_or_else(|| "https://graph.microsoft.com/v1.0".to_owned())
            .trim_end_matches('/')
            .to_owned();
        Some(Self {
            tenant,
            mailbox,
            catalogue_key,
            gateway_id,
            api_base,
            bearer_token,
        })
    }
}

/// Counts of inbound messages ingested and outbound replies sent in one poll cycle.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MailSyncSummary {
    /// Number of unread Graph messages ingested (new or threaded).
    pub ingested: usize,
    /// Number of queued outbound case replies dispatched via Graph `sendMail`.
    pub sent: usize,
}

/// Runs one configured Graph mail cycle inside `jobs::spawn` when env vars are set.
///
/// # Errors
///
/// When Graph HTTP requests or database operations fail.
pub async fn tick(pool: &PgPool, production: bool) -> Result<MailSyncSummary> {
    let Some(cfg) = GraphMailConfig::from_env() else {
        return Ok(MailSyncSummary::default());
    };
    let client = axa::http_client::Client::builder()
        .https_only(production)
        .max_redirects(0)
        .build()
        .map_err(axa::Error::wrap)?;
    sync_with_axa(pool, &cfg, &client).await
}

async fn sync_with_axa(
    pool: &PgPool,
    cfg: &GraphMailConfig,
    client: &axa::http_client::Client,
) -> Result<MailSyncSummary> {
    let mut summary = MailSyncSummary::default();
    let list_url = format!(
        "{}/users/{}/mailFolders/Inbox/messages?$filter=isRead%20eq%20false&$top=20&$select=id,from",
        cfg.api_base, cfg.mailbox
    );
    let auth = format!("Bearer {}", cfg.bearer_token);
    let list_res = client
        .get(&list_url)
        .map_err(axa::Error::wrap)?
        .header("authorization", &auth)
        .send()
        .await
        .map_err(axa::Error::wrap)?
        .error_for_status()
        .map_err(axa::Error::wrap)?;
    let list_body: Value = list_res.json().await.map_err(axa::Error::wrap)?;
    for msg in list_body["value"].as_array().into_iter().flatten() {
        let Some(id) = msg["id"].as_str() else {
            continue;
        };
        let sender = msg["from"]["emailAddress"]["address"]
            .as_str()
            .unwrap_or_default();
        let raw_url = format!(
            "{}/users/{}/messages/{id}/$value",
            cfg.api_base, cfg.mailbox
        );
        let raw = client
            .get(&raw_url)
            .map_err(axa::Error::wrap)?
            .header("authorization", &auth)
            .send()
            .await
            .map_err(axa::Error::wrap)?
            .error_for_status()
            .map_err(axa::Error::wrap)?
            .bytes()
            .await
            .map_err(axa::Error::wrap)?;
        if crate::routes::email::ingest_raw(
            pool,
            &cfg.tenant,
            &cfg.gateway_id,
            &cfg.catalogue_key,
            sender,
            &raw,
        )
        .await
        .is_ok()
        {
            let mark_url = format!("{}/users/{}/messages/{id}", cfg.api_base, cfg.mailbox);
            let _ = client
                .request(reqwest::Method::PATCH, &mark_url)
                .map_err(axa::Error::wrap)?
                .header("authorization", &auth)
                .header("content-type", "application/json")
                .body(json!({"isRead": true}).to_string())
                .send()
                .await;
            summary.ingested += 1;
        }
    }

    while let Some(reply) =
        crate::routes::email::claim_next(pool, &cfg.tenant, &cfg.gateway_id).await?
    {
        let Some(reply_id) = reply["id"].as_str().and_then(|s| s.parse::<Uuid>().ok()) else {
            break;
        };
        let send_url = format!("{}/users/{}/sendMail", cfg.api_base, cfg.mailbox);
        let payload = build_send_mail_payload(&reply);
        let sent = client
            .post(&send_url)
            .map_err(axa::Error::wrap)?
            .header("authorization", &auth)
            .header("content-type", "application/json")
            .body(payload.to_string())
            .send()
            .await
            .map_err(axa::Error::wrap)?
            .error_for_status();
        if sent.is_ok() {
            crate::routes::email::mark_delivered(pool, &cfg.tenant, &cfg.gateway_id, reply_id)
                .await?;
            summary.sent += 1;
        } else {
            break;
        }
    }
    Ok(summary)
}

/// Runs one Microsoft Graph sync cycle using a caller-supplied `reqwest::Client` (used in
/// integration tests against a local loopback Graph mock server).
///
/// # Errors
///
/// When Graph HTTP requests or database operations fail.
pub async fn sync_with_reqwest(
    pool: &PgPool,
    cfg: &GraphMailConfig,
    client: &reqwest::Client,
) -> Result<MailSyncSummary> {
    let mut summary = MailSyncSummary::default();
    let list_url = format!(
        "{}/users/{}/mailFolders/Inbox/messages?$filter=isRead%20eq%20false&$top=20&$select=id,from",
        cfg.api_base, cfg.mailbox
    );
    let auth = format!("Bearer {}", cfg.bearer_token);
    let list_body: Value = client
        .get(&list_url)
        .header("authorization", &auth)
        .send()
        .await
        .map_err(axa::Error::wrap)?
        .error_for_status()
        .map_err(axa::Error::wrap)?
        .json()
        .await
        .map_err(axa::Error::wrap)?;
    for msg in list_body["value"].as_array().into_iter().flatten() {
        let Some(id) = msg["id"].as_str() else {
            continue;
        };
        let sender = msg["from"]["emailAddress"]["address"]
            .as_str()
            .unwrap_or_default();
        let raw_url = format!(
            "{}/users/{}/messages/{id}/$value",
            cfg.api_base, cfg.mailbox
        );
        let raw = client
            .get(&raw_url)
            .header("authorization", &auth)
            .send()
            .await
            .map_err(axa::Error::wrap)?
            .error_for_status()
            .map_err(axa::Error::wrap)?
            .bytes()
            .await
            .map_err(axa::Error::wrap)?;
        if crate::routes::email::ingest_raw(
            pool,
            &cfg.tenant,
            &cfg.gateway_id,
            &cfg.catalogue_key,
            sender,
            &raw,
        )
        .await
        .is_ok()
        {
            let mark_url = format!("{}/users/{}/messages/{id}", cfg.api_base, cfg.mailbox);
            client
                .patch(&mark_url)
                .header("authorization", &auth)
                .json(&json!({"isRead": true}))
                .send()
                .await
                .map_err(axa::Error::wrap)?
                .error_for_status()
                .map_err(axa::Error::wrap)?;
            summary.ingested += 1;
        }
    }

    while let Some(reply) =
        crate::routes::email::claim_next(pool, &cfg.tenant, &cfg.gateway_id).await?
    {
        let Some(reply_id) = reply["id"].as_str().and_then(|s| s.parse::<Uuid>().ok()) else {
            break;
        };
        let send_url = format!("{}/users/{}/sendMail", cfg.api_base, cfg.mailbox);
        let payload = build_send_mail_payload(&reply);
        client
            .post(&send_url)
            .header("authorization", &auth)
            .json(&payload)
            .send()
            .await
            .map_err(axa::Error::wrap)?
            .error_for_status()
            .map_err(axa::Error::wrap)?;
        crate::routes::email::mark_delivered(pool, &cfg.tenant, &cfg.gateway_id, reply_id).await?;
        summary.sent += 1;
    }
    Ok(summary)
}

fn build_send_mail_payload(reply: &Value) -> Value {
    let to = reply["to"].as_str().unwrap_or_default();
    let body = reply["body"].as_str().unwrap_or_default();
    let in_reply_to = reply["in_reply_to"].as_str().unwrap_or_default();
    json!({
        "message": {
            "subject": "Re: Your service request",
            "body": {"contentType": "Text", "content": body},
            "toRecipients": [{"emailAddress": {"address": to}}],
            "internetMessageHeaders": [
                {"name": "In-Reply-To", "value": format!("<{in_reply_to}>")},
                {"name": "References", "value": format!("<{in_reply_to}>")}
            ]
        },
        "saveToSentItems": true
    })
}
