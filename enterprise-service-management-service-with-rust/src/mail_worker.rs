//! Built-in opt-in Microsoft Graph API mail worker reusing `domain::email` and `routes::email`
//! threading, erasure protection, and `FOR UPDATE SKIP LOCKED` outbound reply delivery.
//!
//! Off unless `ESM_GRAPH_TENANT`, `ESM_GRAPH_MAILBOX`, `ESM_GRAPH_CATALOGUE_KEY`, and
//! `ESM_GRAPH_TOKEN` (or `ESM_GRAPH_TOKEN_FILE`) are configured.

use axa::{Result, http_client::reqwest};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use enterprise_service_management_domain::email::{dmarc_passed, parse};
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
        let bearer_token = axa::environment::secret_from_env("ESM_GRAPH_TOKEN").ok()??;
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
    sync(pool, &cfg, &client).await
}

/// Runs one Graph cycle over `client`. This is the code production runs; tests call it with a
/// client allowed to reach a loopback stand-in.
///
/// # Errors
///
/// When Graph HTTP requests or database operations fail.
pub async fn sync(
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
        match receive(pool, cfg, client, id, sender).await {
            Ok(mark) => {
                summary.ingested += usize::from(mark == Mark::Taken);
                if let Err(why) = mark_read(cfg, client, id, mark).await {
                    tracing::warn!(message = %id, %why, "graph message could not be marked read");
                }
            }
            // Left unread, to be tried again.
            Err(why) => tracing::warn!(message = %id, %why, "graph message not ingested"),
        }
    }

    while let Some(reply) =
        crate::routes::email::claim_next(pool, &cfg.tenant, &cfg.gateway_id).await?
    {
        let Some(reply_id) = reply["id"].as_str().and_then(|s| s.parse::<Uuid>().ok()) else {
            break;
        };
        match send(cfg, client, &reply).await {
            Ok(()) => {
                crate::routes::email::mark_delivered(pool, &cfg.tenant, &cfg.gateway_id, reply_id)
                    .await?;
                summary.sent += 1;
            }
            // Graph will not take this message. Count it, and go on to the next.
            Err(SendError::Refused(status)) => {
                tracing::warn!(reply = %reply_id, %status, "graph refused a reply");
                crate::routes::email::mark_refused(pool, &cfg.tenant, &cfg.gateway_id, reply_id)
                    .await?;
            }
            // Sign-on, throttling, an outage or the network: no fault of the message, and the
            // next one would fare no better. The claim lapses and it is tried again.
            Err(SendError::Unavailable(why)) => {
                tracing::warn!(reply = %reply_id, %why, "graph cannot send replies now");
                break;
            }
        }
    }
    Ok(summary)
}

/// What became of one unread message that needs no second look.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    /// Ingested, or automatic mail that is ignored.
    Taken,
    /// Refused for good. It is marked read, so that it does not hold up the queue, and given the
    /// category `ESM refused`, so that a person can find it.
    Refused,
}

async fn receive(
    pool: &PgPool,
    cfg: &GraphMailConfig,
    client: &axa::http_client::Client,
    id: &str,
    sender: &str,
) -> Result<Mark> {
    let raw_url = format!(
        "{}/users/{}/messages/{id}/$value",
        cfg.api_base, cfg.mailbox
    );
    let raw = client
        .get(&raw_url)
        .map_err(axa::Error::wrap)?
        .header("authorization", format!("Bearer {}", cfg.bearer_token))
        .send()
        .await
        .map_err(axa::Error::wrap)?
        .error_for_status()
        .map_err(axa::Error::wrap)?
        .bytes()
        .await
        .map_err(axa::Error::wrap)?;
    // The address is only as good as the mail service's check of it. Automatic mail is ignored
    // whoever sent it.
    if !dmarc_passed(&raw, sender) && !matches!(parse(&raw, sender), Ok(None)) {
        tracing::warn!(message = %id, "graph message refused: no DMARC pass for its sender");
        return Ok(Mark::Refused);
    }
    let ingested = crate::routes::email::ingest_raw(
        pool,
        &cfg.tenant,
        &cfg.gateway_id,
        &cfg.catalogue_key,
        sender,
        &raw,
    )
    .await;
    match ingested {
        Ok(_) => Ok(Mark::Taken),
        // With no catalogue item to open, the fault is ours: every message is kept for later.
        Err(why @ (axa::Error::CustomError(..) | axa::Error::NotFound))
            if crate::routes::email::intake_open(pool, &cfg.tenant, &cfg.catalogue_key).await? =>
        {
            tracing::warn!(message = %id, %why, "graph message refused");
            Ok(Mark::Refused)
        }
        Err(why) => Err(why),
    }
}

async fn mark_read(
    cfg: &GraphMailConfig,
    client: &axa::http_client::Client,
    id: &str,
    mark: Mark,
) -> Result<()> {
    let change = if mark == Mark::Refused {
        json!({"isRead": true, "categories": ["ESM refused"]})
    } else {
        json!({"isRead": true})
    };
    let url = format!("{}/users/{}/messages/{id}", cfg.api_base, cfg.mailbox);
    client
        .request(reqwest::Method::PATCH, &url)
        .map_err(axa::Error::wrap)?
        .header("authorization", format!("Bearer {}", cfg.bearer_token))
        .header("content-type", "application/json")
        .body(change.to_string())
        .send()
        .await
        .map_err(axa::Error::wrap)?
        .error_for_status()
        .map_err(axa::Error::wrap)?;
    Ok(())
}

enum SendError {
    /// Graph refused this message itself.
    Refused(u16),
    /// Nothing can be sent at the moment.
    Unavailable(String),
}

async fn send(
    cfg: &GraphMailConfig,
    client: &axa::http_client::Client,
    reply: &Value,
) -> std::result::Result<(), SendError> {
    let url = format!("{}/users/{}/sendMail", cfg.api_base, cfg.mailbox);
    // Graph takes standard headers only from a MIME message, base64 encoded as `text/plain`.
    let response = client
        .post(&url)
        .map_err(|why| SendError::Unavailable(why.to_string()))?
        .header("authorization", format!("Bearer {}", cfg.bearer_token))
        .header("content-type", "text/plain")
        .body(STANDARD.encode(reply_mime(&cfg.mailbox, reply)))
        .send()
        .await
        .map_err(|why| SendError::Unavailable(why.to_string()))?;
    match response.status().as_u16() {
        200..=299 => Ok(()),
        status @ (400 | 413 | 422) => Err(SendError::Refused(status)),
        status => Err(SendError::Unavailable(format!("status {status}"))),
    }
}

/// The reply as RFC 5322 text. Every header value comes from the configuration or from a mail
/// address or Message-ID that was checked for line breaks when it was received.
fn reply_mime(from: &str, reply: &Value) -> String {
    let text = |key: &str| reply[key].as_str().unwrap_or_default();
    let (to, message_id, parent) = (text("to"), text("message_id"), text("in_reply_to"));
    let encoded = STANDARD.encode(text("body"));
    let lines = encoded
        .as_bytes()
        .chunks(76)
        .map(String::from_utf8_lossy)
        .collect::<Vec<_>>()
        .join("\r\n");
    format!(
        "From: {from}\r\nTo: {to}\r\nSubject: Re: Your service request\r\n\
         Message-ID: <{message_id}>\r\nIn-Reply-To: <{parent}>\r\nReferences: <{parent}>\r\n\
         Auto-Submitted: auto-generated\r\nMIME-Version: 1.0\r\n\
         Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n\
         {lines}\r\n"
    )
}
