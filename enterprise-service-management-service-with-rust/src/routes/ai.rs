//! Opt-in tenant-owned AI/LLM policy, OpenAI-compatible adapter, and guardrailed
//! human-in-the-loop agentic action proposals (spec §6.9, OQ-3).
//!
//! Default OFF. No employee text leaves the tenant unless an administrator opts in and
//! configures a provider endpoint; restricted-department cases are strictly excluded unless
//! `allow_restricted` is explicitly enabled, and internal staff notes are never sent.

use axa::prelude::*;
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    cases::{self, Access},
    id as parse_id, invalid,
};
use crate::{
    audit,
    auth::{Caller, forbidden},
    db,
};

const VALID_TOOLS: &[&str] = &["comment_draft", "set_priority", "assign_case", "draft_kb"];
const VALID_MODES: &[&str] = &["triage", "summary", "draft_reply", "draft_kb"];
const VALID_PRIORITIES: &[&str] = &["low", "normal", "high", "urgent"];

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/api")
        .add("/ai/policy", get(get_policy).put(put_policy))
        .add("/cases/{id}/ai/assist", post(assist_case))
        .add(
            "/cases/{id}/ai/actions",
            get(list_actions).post(propose_action),
        )
        .add(
            "/cases/{id}/ai/actions/{action_id}/decide",
            post(decide_action),
        )
}

#[derive(sqlx::FromRow)]
struct PolicyRow {
    enabled: bool,
    provider_url: Option<String>,
    model: String,
    api_key: Option<String>,
    allow_restricted: bool,
    allowed_tools: sqlx::types::Json<Vec<String>>,
    max_actions_per_day: i32,
}

async fn load_policy(tx: &mut db::Tx) -> Result<Option<PolicyRow>> {
    Ok(sqlx::query_as(
        "SELECT enabled, provider_url, model, api_key, allow_restricted, allowed_tools, max_actions_per_day \
         FROM ai_policies LIMIT 1",
    )
    .fetch_optional(&mut **tx)
    .await?)
}

async fn get_policy(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    caller.require_admin()?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let row = load_policy(&mut tx).await?;
    let out = match row {
        Some(p) => json!({
            "enabled": p.enabled,
            "provider_url": p.provider_url,
            "model": p.model,
            "has_api_key": p.api_key.as_deref().is_some_and(|k| !k.is_empty()),
            "allow_restricted": p.allow_restricted,
            "allowed_tools": p.allowed_tools.0,
            "max_actions_per_day": p.max_actions_per_day,
        }),
        None => json!({
            "enabled": false,
            "provider_url": null,
            "model": "",
            "has_api_key": false,
            "allow_restricted": false,
            "allowed_tools": [],
            "max_actions_per_day": 50,
        }),
    };
    format::json(out)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PolicyInput {
    enabled: bool,
    #[serde(default)]
    provider_url: Option<String>,
    #[serde(default)]
    model: String,
    #[serde(default)]
    api_key: Option<String>,
    #[serde(default)]
    allow_restricted: bool,
    #[serde(default)]
    allowed_tools: Vec<String>,
    #[serde(default = "default_cap")]
    max_actions_per_day: i32,
}

/// The URL as the audit log keeps it: no user name, password, query or fragment, any of which
/// may carry a key.
fn without_credentials(url: &str) -> String {
    let Ok(mut parsed) = axa::http_client::reqwest::Url::parse(url) else {
        return "unreadable".to_owned();
    };
    // Neither can fail for a URL with a host, which is the only kind that can be called.
    let _ = parsed.set_username("");
    let _ = parsed.set_password(None);
    parsed.set_query(None);
    parsed.set_fragment(None);
    parsed.to_string()
}

fn default_cap() -> i32 {
    50
}

async fn put_policy(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(input): Json<PolicyInput>,
) -> Result<Response> {
    caller.require_admin()?;
    if !(1..=10_000).contains(&input.max_actions_per_day) {
        return invalid("max_actions_per_day must be between 1 and 10000");
    }
    for tool in &input.allowed_tools {
        if !VALID_TOOLS.contains(&tool.as_str()) {
            return invalid(format!("unsupported AI tool '{tool}'"));
        }
    }
    let provider_url = input
        .provider_url
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(ToOwned::to_owned);
    if let Some(ref url) = provider_url
        && !url.starts_with("https://")
        && !url.starts_with("http://")
    {
        return invalid("provider_url must start with https:// or http://");
    }
    if ctx.environment.is_production_like()
        && provider_url
            .as_deref()
            .is_some_and(|url| !url.starts_with("https://"))
    {
        return invalid("provider_url must be https: case text is sent to it");
    }
    let model = input.model.trim().to_owned();
    if input.enabled && (provider_url.is_none() || model.is_empty()) {
        return invalid("enabling AI policy requires both provider_url and model");
    }

    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let existing = load_policy(&mut tx).await?;
    let provider_url_changed =
        existing.as_ref().and_then(|e| e.provider_url.as_ref()) != provider_url.as_ref();
    let next_api_key = match input.api_key {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(crate::secrets::seal(
                    trimmed,
                    &format!("{}:ai", caller.tenant),
                )?)
            }
        }
        None => existing.and_then(|e| e.api_key),
    };

    sqlx::query(
        "INSERT INTO ai_policies \
           (enabled, provider_url, model, api_key, allow_restricted, allowed_tools, max_actions_per_day, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, now()) \
         ON CONFLICT (tenant) DO UPDATE SET \
           enabled = EXCLUDED.enabled, \
           provider_url = EXCLUDED.provider_url, \
           model = EXCLUDED.model, \
           api_key = EXCLUDED.api_key, \
           allow_restricted = EXCLUDED.allow_restricted, \
           allowed_tools = EXCLUDED.allowed_tools, \
           max_actions_per_day = EXCLUDED.max_actions_per_day, \
           updated_at = now()",
    )
    .bind(input.enabled)
    .bind(&provider_url)
    .bind(&model)
    .bind(&next_api_key)
    .bind(input.allow_restricted)
    .bind(sqlx::types::Json(&input.allowed_tools))
    .bind(input.max_actions_per_day)
    .execute(&mut *tx)
    .await?;

    audit::record(
        &mut tx,
        &caller.sub,
        "ai.policy_updated",
        &caller.tenant,
        json!({
            "enabled": input.enabled,
            "provider_url": provider_url.as_deref().map(without_credentials),
            "provider_url_changed": provider_url_changed,
            "allow_restricted": input.allow_restricted,
            "allowed_tools": input.allowed_tools,
            "max_actions_per_day": input.max_actions_per_day,
        }),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({
        "enabled": input.enabled,
        "provider_url": provider_url,
        "model": model,
        "has_api_key": next_api_key.is_some(),
        "allow_restricted": input.allow_restricted,
        "allowed_tools": input.allowed_tools,
        "max_actions_per_day": input.max_actions_per_day,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AssistInput {
    mode: String,
}

/// The longest answer asked for when `ESM_AI_MAX_TOKENS` is unset.
const DEFAULT_MAX_TOKENS: u32 = 500;

fn max_tokens(configured: Option<&str>) -> u32 {
    let Some(raw) = configured.map(str::trim).filter(|v| !v.is_empty()) else {
        return DEFAULT_MAX_TOKENS;
    };
    match raw.parse() {
        Ok(n) if (1..=100_000).contains(&n) => n,
        _ => {
            tracing::warn!("ESM_AI_MAX_TOKENS is not a number from 1 to 100000; using the default");
            DEFAULT_MAX_TOKENS
        }
    }
}

fn provider_failed(message: &'static str) -> Error {
    Error::CustomError(
        StatusCode::BAD_GATEWAY,
        axa::error::ErrorDetail::new("ai_provider_failed", message),
    )
}

fn build_completion_body(
    model: &str,
    mode: &str,
    case_row: &Value,
    public_comments: &[String],
) -> Value {
    let instruction = match mode {
        "triage" => {
            "Suggest the appropriate queue, priority (low/normal/high/urgent), and key next check."
        }
        "summary" => "Summarise the employee issue and current public status concisely.",
        "draft_reply" => "Draft a polite, clear public reply to the requester.",
        _ => "Draft a concise internal knowledge article title and steps to resolve this issue.",
    };
    let subject = case_row["subject"].as_str().unwrap_or_default();
    let description = case_row["description"].as_str().unwrap_or_default();
    let kind = case_row["kind"].as_str().unwrap_or("request");
    let priority = case_row["priority"].as_str().unwrap_or("normal");
    let comments_block = if public_comments.is_empty() {
        String::new()
    } else {
        format!("\nPublic comments:\n{}", public_comments.join("\n---\n"))
    };
    json!({
        "model": model,
        "temperature": 0.2,
        "max_tokens": max_tokens(std::env::var("ESM_AI_MAX_TOKENS").ok().as_deref()),
        "messages": [
            {
                "role": "system",
                "content": format!("You are an enterprise service desk assistant. {instruction}")
            },
            {
                "role": "user",
                "content": format!(
                    "Kind: {kind}\nPriority: {priority}\nSubject: {subject}\nDescription: {description}{comments_block}"
                )
            }
        ]
    })
}

async fn prepare_assist_request(
    pool: &sqlx::PgPool,
    caller: &Caller,
    case_id: Uuid,
    mode: &str,
) -> Result<(String, String, Option<String>, Value)> {
    let mut tx = db::begin(pool, &caller.tenant).await?;
    let (case_row, access) = cases::load(&mut tx, caller, case_id, false).await?;
    if access != Access::Agent {
        return forbidden("only owning-department staff may request AI assistance on a case");
    }
    let Some(policy) = load_policy(&mut tx).await? else {
        return invalid("tenant AI policy is not enabled");
    };
    if !policy.enabled {
        return invalid("tenant AI policy is not enabled");
    }
    let restricted = case_row["restricted"].as_bool().unwrap_or(false);
    if restricted && !policy.allow_restricted {
        return invalid("tenant AI policy excludes restricted-department cases");
    }
    let Some(provider_url) = policy.provider_url else {
        return invalid("tenant AI policy has no provider_url");
    };
    let api_key = policy
        .api_key
        .as_deref()
        .map(|stored| crate::secrets::open(stored, &format!("{}:ai", caller.tenant)))
        .transpose()?;
    // Strictly public comments only — internal staff notes never leave the service.
    let public_comments: Vec<String> = sqlx::query_scalar(
        "SELECT body FROM comments WHERE case_id = $1 AND NOT internal \
         ORDER BY created_at DESC LIMIT 5",
    )
    .bind(case_id)
    .fetch_all(&mut *tx)
    .await?;
    let body = build_completion_body(&policy.model, mode, &case_row, &public_comments);
    Ok((provider_url, policy.model, api_key, body))
}

async fn record_assist_audit(
    pool: &sqlx::PgPool,
    caller: &Caller,
    case_id: Uuid,
    mode: &str,
    model: &str,
) -> Result<()> {
    let mut tx = db::begin(pool, &caller.tenant).await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "ai.assisted",
        &case_id.to_string(),
        json!({"mode": mode, "model": model}),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Asks the tenant's OpenAI-compatible provider about one case over `client`. This is the code
/// production runs; tests call it with a client allowed to reach a loopback stand-in.
///
/// # Errors
///
/// When the policy or the case refuses, or the provider fails.
pub async fn assist(
    pool: &sqlx::PgPool,
    caller: &Caller,
    case_id: Uuid,
    mode: &str,
    client: &axa::http_client::Client,
) -> Result<Value> {
    if !VALID_MODES.contains(&mode) {
        return invalid("mode must be triage, summary, draft_reply or draft_kb");
    }
    let (provider_url, model, api_key, body) =
        prepare_assist_request(pool, caller, case_id, mode).await?;
    let mut req = client
        .post(&provider_url)
        .map_err(|why| {
            tracing::warn!(%why, "AI provider URL refused");
            if matches!(why, axa::http_client::Refused::Scheme) {
                let refused = "the AI provider URL must be https";
                return Error::CustomError(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    axa::error::ErrorDetail::new("invalid", refused),
                );
            }
            provider_failed("AI provider URL refused")
        })?
        .header("content-type", "application/json");
    if let Some(ref key) = api_key {
        req = req.header("authorization", format!("Bearer {key}"));
    }
    let resp = req
        .body(body.to_string())
        .send()
        .await
        .map_err(|why| {
            tracing::warn!(%why, "AI provider request failed");
            provider_failed("AI provider request failed")
        })?
        .error_for_status()
        .map_err(|_| provider_failed("AI provider returned an error"))?;
    let parsed: Value = resp.json().await.map_err(Error::wrap)?;
    let choice = &parsed["choices"][0];
    let content = choice["message"]["content"].as_str().unwrap_or_default();
    // The provider has the case text whatever it answered, so the request is audited either way.
    record_assist_audit(pool, caller, case_id, mode, &model).await?;
    if content.trim().is_empty() {
        return Err(provider_failed("AI provider returned an empty reply"));
    }
    Ok(json!({
        "mode": mode,
        "model": model,
        "output": content,
        "truncated": choice["finish_reason"] == "length",
    }))
}

async fn assist_case(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
    Json(input): Json<AssistInput>,
) -> Result<Response> {
    let case_id = parse_id(&case)?;
    let client = axa::http_client::Client::builder()
        .https_only(ctx.environment.is_production_like())
        .max_redirects(0)
        .build()
        .map_err(Error::wrap)?;
    format::json(assist(&ctx.db, &caller, case_id, &input.mode, &client).await?)
}

async fn list_actions(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
) -> Result<Response> {
    let case_id = parse_id(&case)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (_, access) = cases::load(&mut tx, &caller, case_id, false).await?;
    if access != Access::Agent {
        return forbidden("only owning-department staff may inspect AI action proposals");
    }
    let items: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object( \
           'id', id, 'tool', tool, 'arguments', arguments, 'rationale', rationale, \
           'proposed_by', proposed_by, 'status', status, 'decided_by', decided_by, \
           'decided_at', decided_at, 'created_at', created_at) \
         FROM ai_action_proposals WHERE case_id = $1 ORDER BY created_at DESC",
    )
    .bind(case_id)
    .fetch_all(&mut *tx)
    .await?;
    format::json(json!({"items": items}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProposeActionInput {
    tool: String,
    #[serde(default)]
    arguments: Value,
    #[serde(default)]
    rationale: String,
}

async fn propose_action(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
    Json(input): Json<ProposeActionInput>,
) -> Result<Response> {
    let case_id = parse_id(&case)?;
    if !VALID_TOOLS.contains(&input.tool.as_str()) {
        return invalid(
            "unsupported tool; allowed: comment_draft, set_priority, assign_case, draft_kb",
        );
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (case_row, access) = cases::load(&mut tx, &caller, case_id, false).await?;
    if access != Access::Agent {
        return forbidden("only owning-department staff may propose AI actions");
    }
    let Some(policy) = load_policy(&mut tx).await? else {
        return invalid("tenant AI policy is not enabled");
    };
    if !policy.enabled {
        return invalid("tenant AI policy is not enabled");
    }
    let restricted = case_row["restricted"].as_bool().unwrap_or(false);
    if restricted && !policy.allow_restricted {
        return invalid("tenant AI policy excludes restricted-department cases");
    }
    if !policy.allowed_tools.0.iter().any(|t| t == &input.tool) {
        return invalid(format!(
            "tool '{}' is not in tenant allowed_tools",
            input.tool
        ));
    }
    let today_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ai_action_proposals WHERE created_at >= now() - interval '24 hours'",
    )
    .fetch_one(&mut *tx)
    .await?;
    if today_count >= i64::from(policy.max_actions_per_day) {
        return invalid("tenant daily AI action proposal limit reached");
    }

    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO ai_action_proposals (case_id, tool, arguments, rationale, proposed_by) \
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(case_id)
    .bind(&input.tool)
    .bind(&input.arguments)
    .bind(input.rationale.trim())
    .bind(&caller.sub)
    .fetch_one(&mut *tx)
    .await?;

    audit::record(
        &mut tx,
        &caller.sub,
        "ai.action_proposed",
        &id.to_string(),
        json!({"case_id": case_id, "tool": input.tool}),
    )
    .await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"id": id, "status": "pending", "tool": input.tool})),
    )
        .into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DecideActionInput {
    decision: String,
}

async fn execute_approved_tool(
    tx: &mut db::Tx,
    caller: &Caller,
    case_id: Uuid,
    case_row: &Value,
    tool: &str,
    args: &Value,
) -> Result<()> {
    match tool {
        "set_priority" => {
            let priority = args["priority"].as_str().unwrap_or("");
            if !VALID_PRIORITIES.contains(&priority) {
                return invalid("arguments.priority must be low, normal, high or urgent");
            }
            let priority = serde_json::from_value(Value::from(priority))?;
            cases::change_fields(tx, case_id, case_row, Some(priority), None, &caller.sub).await?;
        }
        "assign_case" => {
            let assignee = args["assignee"].as_str().map_or("", str::trim);
            if assignee.is_empty() {
                return invalid("arguments.assignee is required");
            }
            let assignee = Some(assignee.to_owned());
            cases::change_fields(tx, case_id, case_row, None, assignee, &caller.sub).await?;
        }
        "comment_draft" => {
            let body = args["body"].as_str().map_or("", str::trim);
            if body.is_empty() || body.len() > 10_000 {
                return invalid("arguments.body must be 1 to 10000 characters");
            }
            let internal = args["internal"].as_bool().unwrap_or(true);
            sqlx::query(
                "INSERT INTO comments (case_id, author, body, internal) VALUES ($1, $2, $3, $4)",
            )
            .bind(case_id)
            .bind(&caller.sub)
            .bind(body)
            .bind(internal)
            .execute(&mut **tx)
            .await?;
        }
        "draft_kb" => {
            let title = args["title"].as_str().map_or("", str::trim);
            let body = args["body"].as_str().map_or("", str::trim);
            if title.is_empty() || body.is_empty() {
                return invalid("arguments.title and arguments.body are required");
            }
            let dept_id: Uuid = sqlx::query_scalar("SELECT department_id FROM cases WHERE id = $1")
                .bind(case_id)
                .fetch_one(&mut **tx)
                .await?;
            // The draft carries the case's words, so it stays tied to the case (spec §6.12).
            sqlx::query(
                "INSERT INTO knowledge_articles \
                   (department_id, title, body, published, source_case_id) \
                 VALUES ($1, $2, $3, false, $4)",
            )
            .bind(dept_id)
            .bind(title)
            .bind(body)
            .bind(case_id)
            .execute(&mut **tx)
            .await?;
        }
        _ => return invalid("unsupported tool"),
    }
    Ok(())
}

async fn decide_action(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path((case, action)): Path<(String, String)>,
    Json(input): Json<DecideActionInput>,
) -> Result<Response> {
    if !matches!(input.decision.as_str(), "approve" | "reject") {
        return invalid("decision must be approve or reject");
    }
    let case_id = parse_id(&case)?;
    let action_id = parse_id(&action)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (case_row, access) = cases::load(&mut tx, &caller, case_id, true).await?;
    if access != Access::Agent {
        return forbidden("only owning-department staff may approve or reject AI actions");
    }
    let row: Option<(String, Value, String, String)> = sqlx::query_as(
        "SELECT tool, arguments, status, proposed_by FROM ai_action_proposals \
         WHERE id = $1 AND case_id = $2 FOR UPDATE",
    )
    .bind(action_id)
    .bind(case_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((tool, args, status, proposed_by)) = row else {
        return Err(Error::NotFound);
    };
    if status != "pending" {
        return invalid("action proposal has already been decided");
    }

    if input.decision == "approve" && proposed_by == caller.sub {
        return forbidden("you cannot approve your own proposal");
    }

    let next_status = if input.decision == "approve" {
        execute_approved_tool(&mut tx, &caller, case_id, &case_row, &tool, &args).await?;
        "approved"
    } else {
        "rejected"
    };
    sqlx::query(
        "UPDATE ai_action_proposals SET status = $2, decided_by = $3, decided_at = now() WHERE id = $1",
    )
    .bind(action_id)
    .bind(next_status)
    .bind(&caller.sub)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        if next_status == "approved" {
            "ai.action_approved"
        } else {
            "ai.action_rejected"
        },
        &action_id.to_string(),
        json!({"case_id": case_id, "tool": tool}),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({"id": action_id, "status": next_status, "tool": tool}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_limit_is_configurable_and_falls_back_when_unusable() {
        assert_eq!(max_tokens(None), 500);
        assert_eq!(max_tokens(Some(" 2000 ")), 2000);
        for unusable in ["", "0", "-1", "many", "100001"] {
            assert_eq!(max_tokens(Some(unusable)), 500, "{unusable}");
        }
    }
}
