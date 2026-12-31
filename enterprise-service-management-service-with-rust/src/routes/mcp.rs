//! Opt-in caller-scoped Model Context Protocol (MCP) JSON-RPC 2.0 endpoint (spec §9).
//!
//! Runs strictly behind the authenticated `Caller` extractor — preserving bearer-token
//! verification, deactivated-user checks, rate limits, forced PostgreSQL RLS, `cases::load()`
//! visibility and restricted-case `404`s, and full audit logging.

use axa::prelude::*;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{
    cases::{self, Access},
    id as parse_id,
    search::{self, TriageInput},
};
use crate::{audit, auth::Caller, db};

pub(super) fn routes() -> Routes {
    Routes::new().prefix("/api").add("/mcp", post(handle))
}

#[derive(Deserialize)]
struct RpcRequest {
    jsonrpc: String,
    #[serde(default)]
    id: Value,
    method: String,
    #[serde(default)]
    params: Value,
}

fn rpc_ok(id: &Value, result: &Value) -> Result<Response> {
    format::json(json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    }))
}

fn rpc_err(id: &Value, code: i32, message: &str) -> Result<Response> {
    format::json(json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message },
    }))
}

fn tool_ok(payload: &Value) -> Value {
    json!({
        "content": [{ "type": "text", "text": payload.to_string() }],
        "structuredContent": payload,
        "isError": false,
    })
}

fn tool_err(message: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": message }],
        "isError": true,
    })
}

fn tool_definitions() -> Value {
    json!({
        "tools": [
            {
                "name": "get_blueprint",
                "description": "Return a caller-scoped semantic map of tenant languages, departments, active service catalogue schemas and workflow keys.",
                "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
            },
            {
                "name": "search_esm",
                "description": "Search active catalogue items, published knowledge articles and full-visibility cases using PostgreSQL full-text search.",
                "inputSchema": {
                    "type": "object",
                    "required": ["q"],
                    "properties": {
                        "q": { "type": "string", "minLength": 1, "maxLength": 200 },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 20 }
                    },
                    "additionalProperties": false
                }
            },
            {
                "name": "list_cases",
                "description": "List cases visible to the authenticated caller (restricted subjects are masked unless permitted).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "status": { "type": "string" },
                        "kind": { "type": "string" },
                        "mine": { "type": "boolean" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                    },
                    "additionalProperties": false
                }
            },
            {
                "name": "get_case",
                "description": "Read a single case by UUID using ESM visibility rules (unseen or restricted cases return not found).",
                "inputSchema": {
                    "type": "object",
                    "required": ["id"],
                    "properties": { "id": { "type": "string", "format": "uuid" } },
                    "additionalProperties": false
                }
            },
            {
                "name": "suggest_triage",
                "description": "Suggest matching catalogue item, published knowledge articles and similar visible cases locally via PostgreSQL full-text search.",
                "inputSchema": {
                    "type": "object",
                    "required": ["subject"],
                    "properties": {
                        "subject": { "type": "string", "minLength": 1 },
                        "description": { "type": "string" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 10 }
                    },
                    "additionalProperties": false
                }
            },
            {
                "name": "create_case",
                "description": "Open a new service request or incident on behalf of the authenticated caller with full form validation, SLA targets and audit trail.",
                "inputSchema": {
                    "type": "object",
                    "required": ["catalogue_key", "subject"],
                    "properties": {
                        "catalogue_key": { "type": "string" },
                        "subject": { "type": "string" },
                        "description": { "type": "string" },
                        "form": { "type": "object" },
                        "language": { "type": "string" }
                    },
                    "additionalProperties": false
                }
            }
        ]
    })
}

async fn run_blueprint(tx: &mut db::Tx, caller: &Caller) -> Result<Value> {
    let (primary, secondary): (String, Option<String>) = sqlx::query_as(
        "SELECT primary_language, secondary_language FROM tenants WHERE id = current_setting('esm.tenant')",
    )
    .fetch_one(&mut **tx)
    .await?;
    let departments: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('key', key, 'name', name, 'restricted', restricted) \
         FROM departments ORDER BY key",
    )
    .fetch_all(&mut **tx)
    .await?;
    let catalogue: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object( \
           'key', c.key, 'name', c.name, 'department', d.key, 'kind', c.kind, \
           'priority', c.priority, 'description', c.description, 'form', c.form) \
         FROM catalogue_items c JOIN departments d ON d.id = c.department_id \
         WHERE c.active ORDER BY c.key",
    )
    .fetch_all(&mut **tx)
    .await?;
    let workflows: Vec<Value> = sqlx::query_scalar(
        "SELECT DISTINCT ON (key) jsonb_build_object('key', key, 'name', name, 'version', version) \
         FROM workflows ORDER BY key, version DESC",
    )
    .fetch_all(&mut **tx)
    .await?;
    Ok(tool_ok(&json!({
        "tenant": caller.tenant,
        "caller": {
            "sub": caller.sub,
            "departments": caller.departments,
            "admin": caller.admin,
        },
        "languages": {
            "primary_language": primary,
            "secondary_language": secondary,
        },
        "departments": departments,
        "catalogue": catalogue,
        "workflows": workflows,
    })))
}

async fn run_search(tx: &mut db::Tx, caller: &Caller, args: &Value) -> Result<Value> {
    let q = args["q"].as_str().map_or("", str::trim);
    if q.is_empty() || q.chars().count() > 200 {
        return Ok(tool_err("q is required and at most 200 characters"));
    }
    let limit = args["limit"].as_i64().unwrap_or(10).clamp(1, 20);
    let catalogue: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('key', c.key, 'name', c.name, 'department', d.key, 'kind', c.kind) \
         FROM catalogue_items c JOIN departments d ON d.id = c.department_id \
         WHERE c.active \
           AND to_tsvector('simple', coalesce(c.name, '') || ' ' || coalesce(c.description, '')) \
               @@ websearch_to_tsquery('simple', $1) \
         ORDER BY c.name LIMIT $2",
    )
    .bind(q)
    .bind(limit)
    .fetch_all(&mut **tx)
    .await?;
    let articles: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id', a.id, 'title', a.title, 'department', d.key) \
         FROM knowledge_articles a LEFT JOIN departments d ON d.id = a.department_id \
         WHERE a.published \
           AND to_tsvector('simple', coalesce(a.title, '') || ' ' || coalesce(a.body, '')) \
               @@ websearch_to_tsquery('simple', $1) \
         ORDER BY a.title LIMIT $2",
    )
    .bind(q)
    .bind(limit)
    .fetch_all(&mut **tx)
    .await?;
    let cases: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id', c.id, 'number', c.number, 'kind', c.kind, \
           'status', c.status, 'priority', c.priority, 'department', d.key, 'subject', c.subject) \
         FROM cases c JOIN departments d ON d.id = c.department_id \
         WHERE (c.requester = $1 OR $2::jsonb ? d.key OR ($3 AND NOT d.restricted)) \
           AND to_tsvector('simple', coalesce(c.subject, '') || ' ' || coalesce(c.description, '')) \
               @@ websearch_to_tsquery('simple', $4) \
         ORDER BY c.number DESC LIMIT $5",
    )
    .bind(&caller.sub)
    .bind(caller.departments_json())
    .bind(caller.admin)
    .bind(q)
    .bind(limit)
    .fetch_all(&mut **tx)
    .await?;
    Ok(tool_ok(
        &json!({ "query": q, "catalogue": catalogue, "articles": articles, "cases": cases }),
    ))
}

async fn run_list_cases(tx: &mut db::Tx, caller: &Caller, args: &Value) -> Result<Value> {
    let status = args["status"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let kind = args["kind"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let mine = args["mine"].as_bool().unwrap_or(false);
    let limit = args["limit"].as_i64().unwrap_or(20).clamp(1, 50);
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object( \
           'id', c.id, 'number', c.number, 'kind', c.kind, 'status', c.status, \
           'priority', c.priority, 'department', d.key, 'queue', c.queue, 'assignee', c.assignee, \
           'subject', CASE WHEN c.requester = $1 OR $2::jsonb ? d.key OR ($3 AND NOT d.restricted) \
             THEN c.subject ELSE 'Restricted case' END) \
         FROM cases c JOIN departments d ON d.id = c.department_id \
         WHERE (c.requester = $1 OR $2::jsonb ? d.key OR ($3 AND NOT d.restricted) \
                OR EXISTS (SELECT 1 FROM tasks t JOIN departments td ON td.id = t.department_id \
                           WHERE t.case_id = c.id AND $2::jsonb ? td.key)) \
           AND ($4::text IS NULL OR c.status = $4) \
           AND ($5::text IS NULL OR c.kind = $5) \
           AND (NOT $6 OR c.requester = $1) \
         ORDER BY c.number DESC LIMIT $7",
    )
    .bind(&caller.sub)
    .bind(caller.departments_json())
    .bind(caller.admin)
    .bind(status)
    .bind(kind)
    .bind(mine)
    .bind(limit)
    .fetch_all(&mut **tx)
    .await?;
    Ok(tool_ok(&json!({ "cases": rows })))
}

async fn run_get_case(tx: &mut db::Tx, caller: &Caller, args: &Value) -> Result<Value> {
    let Some(raw_id) = args["id"].as_str() else {
        return Ok(tool_err("id is required"));
    };
    let Ok(case_id) = parse_id(raw_id) else {
        return Ok(tool_err("case not found"));
    };
    let Ok((case, access)) = cases::load(tx, caller, case_id, false).await else {
        return Ok(tool_err("case not found"));
    };
    if case["restricted"].as_bool() == Some(true) && matches!(access, Access::Agent) {
        audit::record(
            tx,
            &caller.sub,
            "case.read_restricted",
            &case_id.to_string(),
            json!({"via": "mcp"}),
        )
        .await?;
    }
    let summary = match access {
        Access::Tasks => json!({
            "id": case["id"],
            "number": case["number"],
            "status": case["status"],
            "priority": case["priority"],
            "department": case["department"],
            "restricted": true,
            "subject": "Restricted case",
        }),
        _ => json!({
            "id": case["id"],
            "number": case["number"],
            "kind": case["kind"],
            "status": case["status"],
            "priority": case["priority"],
            "department": case["department"],
            "queue": case["queue"],
            "assignee": case["assignee"],
            "subject": case["subject"],
            "description": case["description"],
            "restricted": case["restricted"],
            "created_at": case["created_at"],
            "response_due": case["response_due"],
            "resolve_due": case["resolve_due"],
        }),
    };
    Ok(tool_ok(&summary))
}

async fn run_triage(tx: &mut db::Tx, caller: &Caller, args: &Value) -> Result<Value> {
    let Some(subject) = args["subject"].as_str() else {
        return Ok(tool_err("subject is required"));
    };
    let input = TriageInput {
        subject: subject.to_owned(),
        description: args["description"].as_str().unwrap_or("").to_owned(),
        exclude_case_id: None,
        limit: args["limit"].as_u64().and_then(|v| u32::try_from(v).ok()),
    };
    match search::triage_for(tx, caller, &input).await {
        Ok(out) => Ok(tool_ok(&out)),
        Err(err) => Ok(tool_err(&err.to_string())),
    }
}

async fn run_create_case(tx: &mut db::Tx, caller: &Caller, args: &Value) -> Result<Value> {
    let Some(catalogue_key) = args["catalogue_key"].as_str() else {
        return Ok(tool_err("catalogue_key is required"));
    };
    let form = args["form"].as_object().cloned().unwrap_or_else(Map::new);
    let request = cases::Request {
        catalogue_key: catalogue_key.to_owned(),
        subject: args["subject"].as_str().unwrap_or("").to_owned(),
        description: args["description"].as_str().unwrap_or("").to_owned(),
        form,
        language: args["language"].as_str().map(ToOwned::to_owned),
    };
    match cases::create_or_nothing(tx, &caller.sub, &caller.sub, "api", request).await {
        Ok((id, number)) => Ok(tool_ok(&json!({ "id": id, "number": number }))),
        Err(err) => Ok(tool_err(&err.to_string())),
    }
}

async fn handle(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(req): Json<RpcRequest>,
) -> Result<Response> {
    if req.jsonrpc != "2.0" {
        return rpc_err(&req.id, -32600, "jsonrpc must be '2.0'");
    }
    match req.method.as_str() {
        "initialize" => rpc_ok(
            &req.id,
            &json!({
                "protocolVersion": "2025-03-26",
                "serverInfo": {
                    "name": "enterprise-service-management",
                    "version": env!("CARGO_PKG_VERSION"),
                },
                "capabilities": { "tools": {} },
            }),
        ),
        "notifications/initialized" | "ping" => rpc_ok(&req.id, &json!({})),
        "tools/list" => rpc_ok(&req.id, &tool_definitions()),
        "tools/call" => {
            let Some(name) = req.params["name"].as_str() else {
                return rpc_err(&req.id, -32602, "params.name is required");
            };
            let args = &req.params["arguments"];
            let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
            let result = match name {
                "get_blueprint" => run_blueprint(&mut tx, &caller).await?,
                "search_esm" => run_search(&mut tx, &caller, args).await?,
                "list_cases" => run_list_cases(&mut tx, &caller, args).await?,
                "get_case" => run_get_case(&mut tx, &caller, args).await?,
                "suggest_triage" => run_triage(&mut tx, &caller, args).await?,
                "create_case" => run_create_case(&mut tx, &caller, args).await?,
                _ => return rpc_err(&req.id, -32602, "unknown tool"),
            };
            tx.commit().await?;
            rpc_ok(&req.id, &result)
        }
        _ => rpc_err(&req.id, -32601, "method not found"),
    }
}
