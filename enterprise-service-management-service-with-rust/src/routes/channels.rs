//! Email and Slack intake (spec §6.3).

use axa::{error::ErrorDetail, prelude::*};
use axum::{
    body::Bytes,
    http::{HeaderMap, StatusCode},
};
use hmac::{Hmac, KeyInit, Mac};
use serde::Deserialize;
use serde_json::{Map, json};
use sha2::Sha256;

use super::{cases, idempotency::Retry, knowledge};
use crate::{
    auth::{Caller, forbidden},
    db,
};

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/api/channels")
        .add("/email", post(email))
        .add("/slack/command", post(slack))
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Email {
    from: String,
    subject: String,
    body: String,
    /// Chosen by the gateway from the address written to.
    catalogue_key: String,
}

/// For a mail gateway holding a machine token. The sender is matched to a provisioned user by address.
async fn email(
    State(ctx): State<AppContext>,
    caller: Caller,
    headers: HeaderMap,
    Json(mail): Json<Email>,
) -> Result<Response> {
    if !caller.service {
        return forbidden("mail gateways only");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let retry = Retry::check(&mut tx, &caller, &headers, ("email", &mail)).await?;
    let user: Option<String> = sqlx::query_scalar(
        "SELECT user_name FROM users WHERE lower(email) = lower($1) AND active LIMIT 1",
    )
    .bind(&mail.from)
    .fetch_optional(&mut *tx)
    .await?;
    let requester = user.unwrap_or_else(|| format!("email:{}", mail.from));
    let request = cases::Request {
        catalogue_key: mail.catalogue_key,
        subject: mail.subject,
        description: mail.body,
        form: Map::new(),
        language: None,
    };
    cases::intake(tx, &caller, &requester, "email", request, retry).await
}

/// Whether `signature` is Slack's `v0` signature of `body` at `timestamp`, and fresh.
fn slack_signed(secret: &str, timestamp: &str, body: &[u8], signature: &str, now: i64) -> bool {
    let fresh = timestamp
        .parse::<i64>()
        .is_ok_and(|t| now.abs_diff(t) <= 300);
    let Some(hex) = signature.strip_prefix("v0=") else {
        return false;
    };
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
    mac.update(b"v0:");
    mac.update(timestamp.as_bytes());
    mac.update(b":");
    mac.update(body);
    fresh && mac.verify_slice(&bytes).is_ok()
}

#[derive(Deserialize)]
struct Command {
    #[serde(default)]
    text: String,
}

/// A Slack slash command: answers with article and catalogue titles, visible only to the asker.
/// Off unless `ESM_SLACK_SIGNING_SECRET` and `ESM_SLACK_TENANT` are set.
async fn slack(State(ctx): State<AppContext>, headers: HeaderMap, body: Bytes) -> Result<Response> {
    let get = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let (Some(secret), Some(tenant)) = (get("ESM_SLACK_SIGNING_SECRET"), get("ESM_SLACK_TENANT"))
    else {
        return Err(Error::NotFound);
    };
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
    };
    let now = jiff::Timestamp::now().as_second();
    if !slack_signed(
        &secret,
        header("x-slack-request-timestamp"),
        &body,
        header("x-slack-signature"),
        now,
    ) {
        return Err(Error::CustomError(
            StatusCode::UNAUTHORIZED,
            ErrorDetail::new("unauthorized", "bad signature"),
        ));
    }
    let command: Command = serde_urlencoded::from_bytes(&body).map_err(Error::wrap)?;
    let mut tx = db::begin(&ctx.db, &tenant).await?;
    let (articles, items) = knowledge::suggest(&mut tx, &command.text).await?;
    let lines: Vec<String> = articles
        .iter()
        .map(|a| format!("Article: {}", a["title"].as_str().unwrap_or_default()))
        .chain(
            items
                .iter()
                .map(|i| format!("Request: {}", i["name"].as_str().unwrap_or_default())),
        )
        .collect();
    let text = if lines.is_empty() {
        "Nothing found. Raise a request in the service portal.".to_string()
    } else {
        lines.join("\n")
    };
    format::json(json!({"response_type": "ephemeral", "text": text}))
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;

    #[test]
    fn slack_signature_must_match_and_be_fresh() {
        let mut mac = Hmac::<Sha256>::new_from_slice(b"s").unwrap();
        mac.update(b"v0:1000:text=hi");
        let sig: String = mac
            .finalize()
            .into_bytes()
            .iter()
            .fold(String::new(), |mut hex, b| {
                let _ = write!(hex, "{b:02x}");
                hex
            });
        let sig = format!("v0={sig}");
        assert!(slack_signed("s", "1000", b"text=hi", &sig, 1100));
        assert!(!slack_signed("s", "1000", b"text=hi", &sig, 2000));
        assert!(!slack_signed("t", "1000", b"text=hi", &sig, 1100));
        assert!(!slack_signed("s", "1000", b"text=ho", &sig, 1100));
        assert!(!slack_signed("s", "1000", b"text=hi", "v0=zz", 1100));
    }
}
