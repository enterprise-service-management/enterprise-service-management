//! PostgreSQL tsvector full-text search across catalogue items, knowledge articles and visible cases.

use std::collections::BTreeSet;

use axa::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::invalid;
use crate::{audit, auth::Caller, db};

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/api")
        .add("/search", get(search))
        .add("/cases/triage", post(triage))
        .add(
            "/settings/semantic",
            get(get_semantic_setting).put(put_semantic_setting),
        )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SemanticSettingInput {
    enabled: bool,
}

async fn get_semantic_setting(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    caller.require_admin()?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let enabled: bool = sqlx::query_scalar(
        "SELECT semantic_dedup_enabled FROM tenants WHERE id = current_setting('esm.tenant')",
    )
    .fetch_one(&mut *tx)
    .await?;
    format::json(json!({"enabled": enabled}))
}

async fn put_semantic_setting(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(input): Json<SemanticSettingInput>,
) -> Result<Response> {
    caller.require_admin()?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    sqlx::query(
        "UPDATE tenants SET semantic_dedup_enabled = $1 WHERE id = current_setting('esm.tenant')",
    )
    .bind(input.enabled)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "settings.semantic_dedup",
        &caller.tenant,
        json!({"enabled": input.enabled}),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({"enabled": input.enabled}))
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
    limit: Option<u32>,
}

/// Searches active catalogue items, published knowledge articles and cases whose subject
/// the caller may read (never matching private subjects of task-only restricted cases).
async fn search(
    State(ctx): State<AppContext>,
    caller: Caller,
    Query(query): Query<SearchQuery>,
) -> Result<Response> {
    let q = query.q.trim();
    if q.is_empty() || q.chars().count() > 200 {
        return invalid("q is required and at most 200 characters");
    }
    let limit = i64::from(query.limit.unwrap_or(10));
    if !(1..=50).contains(&limit) {
        return invalid("limit is from 1 to 50");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;

    let catalogue: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('key', c.key, 'name', c.name, 'secondary_name', c.secondary_name, \
           'department', d.key, 'description', c.description, 'kind', c.kind) \
         FROM catalogue_items c JOIN departments d ON d.id = c.department_id \
         WHERE c.active \
           AND to_tsvector('simple', coalesce(c.name, '') || ' ' || coalesce(c.description, '') || ' ' || \
               coalesce(c.secondary_name, '') || ' ' || coalesce(c.secondary_description, '')) \
               @@ websearch_to_tsquery('simple', $1) \
         ORDER BY ts_rank_cd( \
           to_tsvector('simple', coalesce(c.name, '') || ' ' || coalesce(c.description, '') || ' ' || \
               coalesce(c.secondary_name, '') || ' ' || coalesce(c.secondary_description, '')), \
           websearch_to_tsquery('simple', $1)) DESC, c.name \
         LIMIT $2",
    )
    .bind(q)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await?;

    let articles: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id', a.id, 'title', a.title, 'department', d.key) \
         FROM knowledge_articles a LEFT JOIN departments d ON d.id = a.department_id \
         WHERE a.published \
           AND to_tsvector('simple', coalesce(a.title, '') || ' ' || coalesce(a.body, '')) \
               @@ websearch_to_tsquery('simple', $1) \
         ORDER BY ts_rank_cd( \
           to_tsvector('simple', coalesce(a.title, '') || ' ' || coalesce(a.body, '')), \
           websearch_to_tsquery('simple', $1)) DESC, a.title \
         LIMIT $2",
    )
    .bind(q)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await?;

    let cases: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id', c.id, 'number', c.number, 'kind', c.kind, \
           'status', c.status, 'priority', c.priority, 'department', d.key, 'subject', c.subject) \
         FROM cases c JOIN departments d ON d.id = c.department_id \
         WHERE (c.requester = $1 OR $2::jsonb ? d.key OR ($3 AND NOT d.restricted)) \
           AND to_tsvector('simple', coalesce(c.subject, '') || ' ' || coalesce(c.description, '')) \
               @@ websearch_to_tsquery('simple', $4) \
         ORDER BY ts_rank_cd( \
           to_tsvector('simple', coalesce(c.subject, '') || ' ' || coalesce(c.description, '')), \
           websearch_to_tsquery('simple', $4)) DESC, c.number DESC \
         LIMIT $5",
    )
    .bind(&caller.sub)
    .bind(caller.departments_json())
    .bind(caller.admin)
    .bind(q)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await?;

    format::json(json!({
        "query": q,
        "catalogue": catalogue,
        "articles": articles,
        "cases": cases,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TriageInput {
    pub subject: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub exclude_case_id: Option<Uuid>,
    #[serde(default)]
    pub limit: Option<u32>,
}

/// Builds a safe PostgreSQL `to_tsquery('simple', ...)` OR expression over alphanumeric tokens.
fn or_tsquery(text: &str) -> String {
    let mut seen = BTreeSet::new();
    let mut terms = Vec::new();
    for raw in text.split(|c: char| !c.is_alphanumeric()) {
        let token = raw.to_ascii_lowercase();
        if token.len() >= 3 && seen.insert(token.clone()) {
            terms.push(token);
            if terms.len() >= 12 {
                break;
            }
        }
    }
    terms.join(" | ")
}

/// Local-first triage and similar-case lookup using PostgreSQL `tsvector` under forced RLS
/// (zero external LLM call, never leaking restricted cases outside the caller's departments).
pub(super) async fn triage_for(
    tx: &mut db::Tx,
    caller: &Caller,
    input: &TriageInput,
) -> Result<Value> {
    let combined = format!("{} {}", input.subject.trim(), input.description.trim());
    let combined = combined.trim();
    if combined.is_empty() || combined.chars().count() > 4000 {
        return invalid("subject or description is required (at most 4000 characters)");
    }
    let limit = i64::from(input.limit.unwrap_or(5));
    if !(1..=20).contains(&limit) {
        return invalid("limit is from 1 to 20");
    }
    let query = or_tsquery(combined);
    if query.is_empty() {
        return Ok(json!({
            "suggested_catalogue": null,
            "suggested_articles": [],
            "similar_cases": [],
        }));
    }

    let suggested_catalogue: Option<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('key', c.key, 'name', c.name, 'secondary_name', c.secondary_name, \
           'department', d.key, 'kind', c.kind, 'priority', c.priority) \
         FROM catalogue_items c JOIN departments d ON d.id = c.department_id \
         WHERE c.active \
           AND to_tsvector('simple', coalesce(c.name, '') || ' ' || coalesce(c.description, '') || ' ' || \
               coalesce(c.secondary_name, '') || ' ' || coalesce(c.secondary_description, '')) \
               @@ to_tsquery('simple', $1) \
         ORDER BY ts_rank_cd( \
           to_tsvector('simple', coalesce(c.name, '') || ' ' || coalesce(c.description, '') || ' ' || \
               coalesce(c.secondary_name, '') || ' ' || coalesce(c.secondary_description, '')), \
           to_tsquery('simple', $1)) DESC, c.name \
         LIMIT 1",
    )
    .bind(&query)
    .fetch_optional(&mut **tx)
    .await?;

    let suggested_articles: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id', a.id, 'title', a.title, 'department', d.key) \
         FROM knowledge_articles a LEFT JOIN departments d ON d.id = a.department_id \
         WHERE a.published \
           AND to_tsvector('simple', coalesce(a.title, '') || ' ' || coalesce(a.body, '')) \
               @@ to_tsquery('simple', $1) \
         ORDER BY ts_rank_cd( \
           to_tsvector('simple', coalesce(a.title, '') || ' ' || coalesce(a.body, '')), \
           to_tsquery('simple', $1)) DESC, a.title \
         LIMIT $2",
    )
    .bind(&query)
    .bind(limit)
    .fetch_all(&mut **tx)
    .await?;

    let similar_cases: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object( \
           'id', c.id, 'number', c.number, 'kind', c.kind, 'status', c.status, \
           'priority', c.priority, 'department', d.key, 'subject', c.subject, \
           'resolved_at', c.resolved_at, \
           'latest_public_note', (SELECT m.body FROM comments m WHERE m.case_id = c.id AND NOT m.internal ORDER BY m.created_at DESC LIMIT 1)) \
         FROM cases c JOIN departments d ON d.id = c.department_id \
         WHERE (c.requester = $1 OR $2::jsonb ? d.key OR ($3 AND NOT d.restricted)) \
           AND ($4::uuid IS NULL OR c.id <> $4) \
           AND to_tsvector('simple', coalesce(c.subject, '') || ' ' || coalesce(c.description, '')) \
               @@ to_tsquery('simple', $5) \
         ORDER BY ts_rank_cd( \
           to_tsvector('simple', coalesce(c.subject, '') || ' ' || coalesce(c.description, '')), \
           to_tsquery('simple', $5)) DESC, c.number DESC \
         LIMIT $6",
    )
    .bind(&caller.sub)
    .bind(caller.departments_json())
    .bind(caller.admin)
    .bind(input.exclude_case_id)
    .bind(&query)
    .bind(limit)
    .fetch_all(&mut **tx)
    .await?;

    let (semantic_enabled, semantic_duplicates) =
        find_semantic_duplicates(tx, caller, combined, input.exclude_case_id, limit).await?;

    Ok(json!({
        "suggested_catalogue": suggested_catalogue,
        "suggested_articles": suggested_articles,
        "similar_cases": similar_cases,
        "semantic_enabled": semantic_enabled,
        "semantic_duplicates": semantic_duplicates,
    }))
}

#[derive(sqlx::FromRow)]
struct SemanticCandidate {
    id: Uuid,
    number: i64,
    kind: String,
    status: String,
    priority: String,
    department: String,
    subject: String,
    semantic_vector: Vec<f32>,
}

async fn find_semantic_duplicates(
    tx: &mut db::Tx,
    caller: &Caller,
    combined: &str,
    exclude_case_id: Option<Uuid>,
    limit: i64,
) -> Result<(bool, Vec<Value>)> {
    use enterprise_service_management_domain::semantic;

    let enabled: bool = sqlx::query_scalar(
        "SELECT semantic_dedup_enabled FROM tenants WHERE id = current_setting('esm.tenant')",
    )
    .fetch_one(&mut **tx)
    .await?;
    if !enabled {
        return Ok((false, Vec::new()));
    }
    let query_vec = semantic::embed(combined);
    if query_vec.is_empty() {
        return Ok((true, Vec::new()));
    }

    let rows: Vec<SemanticCandidate> = sqlx::query_as(
        "SELECT c.id, c.number, c.kind, c.status, c.priority, d.key AS department, \
                c.subject, c.semantic_vector \
         FROM cases c JOIN departments d ON d.id = c.department_id \
         WHERE (c.requester = $1 OR $2::jsonb ? d.key OR ($3 AND NOT d.restricted)) \
           AND ($4::uuid IS NULL OR c.id <> $4) \
           AND c.semantic_vector IS NOT NULL \
         ORDER BY c.number DESC LIMIT 200",
    )
    .bind(&caller.sub)
    .bind(caller.departments_json())
    .bind(caller.admin)
    .bind(exclude_case_id)
    .fetch_all(&mut **tx)
    .await?;

    let mut scored: Vec<(f32, SemanticCandidate)> = rows
        .into_iter()
        .filter_map(|row| {
            let sim = semantic::cosine(&query_vec, &row.semantic_vector);
            (sim >= 0.25).then_some((sim, row))
        })
        .collect();
    scored.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| b.1.number.cmp(&a.1.number))
    });
    let max_items = usize::try_from(limit).unwrap_or(5);
    let out = scored
        .into_iter()
        .take(max_items)
        .map(|(sim, c)| {
            json!({
                "id": c.id,
                "number": c.number,
                "kind": c.kind,
                "status": c.status,
                "priority": c.priority,
                "department": c.department,
                "subject": c.subject,
                "similarity": (f64::from(sim) * 1000.0).round() / 1000.0,
            })
        })
        .collect();
    Ok((true, out))
}

async fn triage(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(input): Json<TriageInput>,
) -> Result<Response> {
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let out = triage_for(&mut tx, &caller, &input).await?;
    format::json(out)
}
