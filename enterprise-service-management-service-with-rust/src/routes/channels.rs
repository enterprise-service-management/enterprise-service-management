//! Email and Slack intake (spec §6.3).

use axa::{error::ErrorDetail, prelude::*};
use axum::{
    body::Bytes,
    http::{HeaderMap, StatusCode},
};
use base64::Engine as _;
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::Sha256;

use super::{cases, idempotency::Retry, invalid, knowledge};
use crate::{
    auth::{Caller, forbidden},
    db,
};

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/api/channels")
        .add("/email", post(email))
        .add("/slack/command", post(slack))
        .add("/teams/command", post(teams))
        .add("/chat/handoff", post(chat_handoff))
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
    #[serde(default)]
    user_id: String,
    #[serde(default)]
    user_name: String,
}

#[derive(Debug, PartialEq, Eq)]
enum SlackAction<'a> {
    Create { key: &'a str, subject: &'a str },
    Status(i64),
    Suggest(&'a str),
}

fn parse_slack_command(text: &str) -> SlackAction<'_> {
    let trimmed = text.trim();
    if let Some(rest) = trimmed.strip_prefix("create ") {
        let mut parts = rest.trim().splitn(2, char::is_whitespace);
        if let Some(key) = parts.next().filter(|k| !k.is_empty()) {
            let subject = parts.next().map_or("", str::trim);
            return SlackAction::Create { key, subject };
        }
    }
    if let Some(rest) = trimmed.strip_prefix("status ")
        && let Ok(num) = rest.trim().trim_start_matches('#').parse::<i64>()
        && num > 0
    {
        return SlackAction::Status(num);
    }
    SlackAction::Suggest(trimmed)
}

/// A Slack slash command: supports `create <catalogue_key> <subject>`, `status <number>`
/// (requester's own cases only), or lexical article & catalogue suggestions.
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
    let requester = slack_requester(&mut tx, &command.user_id, &command.user_name).await?;
    let text = match parse_slack_command(&command.text) {
        SlackAction::Create { key, subject } => {
            let req = cases::Request {
                catalogue_key: key.to_owned(),
                subject: subject.to_owned(),
                description: String::new(),
                form: Map::new(),
                language: None,
            };
            match cases::create(&mut tx, &requester, &requester, "slack", req).await {
                Ok((_, number)) => {
                    tx.commit().await?;
                    format!("Created Case #{number}.")
                }
                Err(_) => format!(
                    "Could not open '{key}' from Slack. Please submit it in the web portal if it requires form fields."
                ),
            }
        }
        SlackAction::Status(number) => {
            let row: Option<(String, String)> = sqlx::query_as(
                "SELECT status, priority FROM cases WHERE number = $1 AND requester = $2",
            )
            .bind(number)
            .bind(&requester)
            .fetch_optional(&mut *tx)
            .await?;
            match row {
                Some((status, priority)) => {
                    format!("Case #{number}: {status} ({priority} priority).")
                }
                None => format!("Case #{number} was not found in your requests."),
            }
        }
        SlackAction::Suggest(query) => {
            let (articles, items) = knowledge::suggest(&mut tx, query).await?;
            let lines: Vec<String> = articles
                .iter()
                .map(|a| format!("Article: {}", a["title"].as_str().unwrap_or_default()))
                .chain(items.iter().map(|i| {
                    format!(
                        "Request: {} (key: {})",
                        i["name"].as_str().unwrap_or_default(),
                        i["key"].as_str().unwrap_or_default()
                    )
                }))
                .collect();
            if lines.is_empty() {
                "Nothing found. Raise a request in the service portal.".to_string()
            } else {
                lines.join("\n")
            }
        }
    };
    format::json(json!({"response_type": "ephemeral", "text": text}))
}

async fn slack_requester(tx: &mut db::Tx, user_id: &str, user_name: &str) -> Result<String> {
    if !user_name.trim().is_empty() {
        let matched: Option<String> =
            sqlx::query_scalar("SELECT user_name FROM users WHERE user_name = $1 AND active")
                .bind(user_name.trim())
                .fetch_optional(&mut **tx)
                .await?;
        if let Some(u) = matched {
            return Ok(u);
        }
    }
    let id = user_id.trim();
    Ok(if id.is_empty() {
        "slack:unknown".to_owned()
    } else {
        format!("slack:{id}")
    })
}

/// Verifies Microsoft Teams outgoing webhook `Authorization: HMAC <base64>` signature over `body`.
fn teams_signed(secret_b64: &str, auth_header: &str, body: &[u8]) -> bool {
    let Some(sig_b64) = auth_header.strip_prefix("HMAC ").map(str::trim) else {
        return false;
    };
    let engine = base64::engine::general_purpose::STANDARD;
    let (Ok(key), Ok(sig)) = (engine.decode(secret_b64), engine.decode(sig_b64)) else {
        return false;
    };
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(&key) else {
        return false;
    };
    mac.update(body);
    mac.verify_slice(&sig).is_ok()
}

/// Strips leading `<at>...</at>` mention markup that Teams prefixes onto channel commands.
fn strip_teams_mentions(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find("<at>") {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start..].find("</at>") {
            rest = &rest[start + end + 5..];
        } else {
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out.trim().to_owned()
}

#[derive(Deserialize)]
struct TeamsFrom {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct TeamsActivity {
    #[serde(default)]
    text: String,
    #[serde(default)]
    from: Option<TeamsFrom>,
}

/// Microsoft Teams outgoing webhook command endpoint returning an Adaptive Card response.
/// Off unless `ESM_TEAMS_SIGNING_SECRET` (base64) and `ESM_TEAMS_TENANT` are set.
async fn teams(State(ctx): State<AppContext>, headers: HeaderMap, body: Bytes) -> Result<Response> {
    let get = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let (Some(secret), Some(tenant)) = (get("ESM_TEAMS_SIGNING_SECRET"), get("ESM_TEAMS_TENANT"))
    else {
        return Err(Error::NotFound);
    };
    let auth = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !teams_signed(&secret, auth, &body) {
        return Err(Error::CustomError(
            StatusCode::UNAUTHORIZED,
            ErrorDetail::new("unauthorized", "bad teams signature"),
        ));
    }
    let activity: TeamsActivity = serde_json::from_slice(&body).map_err(Error::wrap)?;
    let cleaned = strip_teams_mentions(&activity.text);
    let from = activity.from.unwrap_or(TeamsFrom {
        id: String::new(),
        name: String::new(),
    });
    let mut tx = db::begin(&ctx.db, &tenant).await?;
    let requester = teams_requester(&mut tx, &from.id, &from.name).await?;
    let (title, summary) = run_channel_command(&mut tx, &requester, "chat", &cleaned).await?;
    tx.commit().await?;
    format::json(json!({
        "type": "message",
        "text": format!("{title}: {summary}"),
        "attachments": [{
            "contentType": "application/vnd.microsoft.card.adaptive",
            "content": {
                "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
                "type": "AdaptiveCard",
                "version": "1.4",
                "body": [
                    {"type": "TextBlock", "size": "Medium", "weight": "Bolder", "text": title},
                    {"type": "TextBlock", "wrap": true, "text": summary}
                ]
            }
        }]
    }))
}

async fn teams_requester(tx: &mut db::Tx, user_id: &str, user_name: &str) -> Result<String> {
    if !user_name.trim().is_empty() {
        let matched: Option<String> = sqlx::query_scalar(
            "SELECT user_name FROM users WHERE (user_name = $1 OR display_name = $1) AND active LIMIT 1",
        )
        .bind(user_name.trim())
        .fetch_optional(&mut **tx)
        .await?;
        if let Some(u) = matched {
            return Ok(u);
        }
    }
    let id = user_id.trim();
    Ok(if id.is_empty() {
        "teams:unknown".to_owned()
    } else {
        format!("teams:{id}")
    })
}

async fn run_channel_command(
    tx: &mut db::Tx,
    requester: &str,
    channel: &'static str,
    text: &str,
) -> Result<(String, String)> {
    match parse_slack_command(text) {
        SlackAction::Create { key, subject } => {
            let req = cases::Request {
                catalogue_key: key.to_owned(),
                subject: subject.to_owned(),
                description: String::new(),
                form: Map::new(),
                language: None,
            };
            match cases::create(tx, requester, requester, channel, req).await {
                Ok((_, number)) => Ok((
                    "Request opened".to_owned(),
                    format!("Created Case #{number}."),
                )),
                Err(_) => Ok((
                    "More details needed".to_owned(),
                    format!(
                        "Could not open '{key}' from chat. Please submit it in the web portal if it requires form fields."
                    ),
                )),
            }
        }
        SlackAction::Status(number) => {
            let row: Option<(String, String)> = sqlx::query_as(
                "SELECT status, priority FROM cases WHERE number = $1 AND requester = $2",
            )
            .bind(number)
            .bind(requester)
            .fetch_optional(&mut **tx)
            .await?;
            match row {
                Some((status, priority)) => Ok((
                    format!("Case #{number}"),
                    format!("Status: {status} ({priority} priority)."),
                )),
                None => Ok((
                    "Case not found".to_owned(),
                    format!("Case #{number} was not found in your requests."),
                )),
            }
        }
        SlackAction::Suggest(query) => {
            let (articles, items) = knowledge::suggest(tx, query).await?;
            let lines: Vec<String> = articles
                .iter()
                .map(|a| format!("Article: {}", a["title"].as_str().unwrap_or_default()))
                .chain(items.iter().map(|i| {
                    format!(
                        "Request: {} (key: {})",
                        i["name"].as_str().unwrap_or_default(),
                        i["key"].as_str().unwrap_or_default()
                    )
                }))
                .collect();
            let body = if lines.is_empty() {
                "Nothing found. Raise a request in the service portal.".to_owned()
            } else {
                lines.join("\n")
            };
            Ok(("Service Desk suggestions".to_owned(), body))
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ChatTurn {
    sender: String,
    text: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ChatHandoff {
    catalogue_key: String,
    #[serde(default)]
    subject: String,
    messages: Vec<ChatTurn>,
    #[serde(default)]
    form: Map<String, Value>,
    #[serde(default)]
    language: Option<String>,
}

/// Hands off a conversational intake transcript to a case under the `chat` channel.
async fn chat_handoff(
    State(ctx): State<AppContext>,
    caller: Caller,
    headers: HeaderMap,
    Json(input): Json<ChatHandoff>,
) -> Result<Response> {
    if input.messages.is_empty() || input.messages.len() > 100 {
        return invalid("messages must contain 1 to 100 turns");
    }
    let mut lines = Vec::with_capacity(input.messages.len());
    for turn in &input.messages {
        if !matches!(turn.sender.as_str(), "user" | "assistant" | "agent") {
            return invalid("sender must be user, assistant or agent");
        }
        let body = turn.text.trim();
        if body.is_empty() {
            return invalid("every message must have text");
        }
        lines.push(format!("[{}] {body}", turn.sender));
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let retry = Retry::check(&mut tx, &caller, &headers, ("chat_handoff", &input)).await?;
    let request = cases::Request {
        catalogue_key: input.catalogue_key,
        subject: input.subject,
        description: format!("Conversational intake transcript:\n{}", lines.join("\n")),
        form: input.form,
        language: input.language,
    };
    cases::intake(tx, &caller, &caller.sub, "chat", request, retry).await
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

    #[test]
    fn slack_command_parses_create_status_and_suggestions() {
        assert_eq!(
            parse_slack_command("create it-incident VPN is down"),
            SlackAction::Create {
                key: "it-incident",
                subject: "VPN is down"
            }
        );
        assert_eq!(parse_slack_command("status #42"), SlackAction::Status(42));
        assert_eq!(parse_slack_command("status 7"), SlackAction::Status(7));
        assert_eq!(
            parse_slack_command("reset my password"),
            SlackAction::Suggest("reset my password")
        );
    }

    #[test]
    fn teams_signature_and_mention_stripping_work() {
        let engine = base64::engine::general_purpose::STANDARD;
        let secret = engine.encode(b"teams-shared-key");
        let body = br#"{"text":"<at>ESM</at> create it-help VPN down"}"#;
        let mut mac = Hmac::<Sha256>::new_from_slice(b"teams-shared-key").unwrap();
        mac.update(body);
        let auth = format!("HMAC {}", engine.encode(mac.finalize().into_bytes()));
        assert!(teams_signed(&secret, &auth, body));
        assert!(!teams_signed(&secret, "HMAC invalid", body));
        assert!(!teams_signed(&secret, &auth, br#"{"text":"tampered"}"#));
        assert_eq!(
            strip_teams_mentions("<at>ESM Bot</at>  status #12 "),
            "status #12"
        );
    }
}
