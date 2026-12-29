//! PostgreSQL tsvector full-text search across catalogue items, knowledge articles and visible cases.

use axa::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use super::invalid;
use crate::{auth::Caller, db};

pub(super) fn routes() -> Routes {
    Routes::new().prefix("/api").add("/search", get(search))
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
        "SELECT jsonb_build_object('key', c.key, 'name', c.name, 'department', d.key, \
           'description', c.description, 'kind', c.kind) \
         FROM catalogue_items c JOIN departments d ON d.id = c.department_id \
         WHERE c.active \
           AND to_tsvector('simple', coalesce(c.name, '') || ' ' || coalesce(c.description, '')) \
               @@ websearch_to_tsquery('simple', $1) \
         ORDER BY ts_rank_cd( \
           to_tsvector('simple', coalesce(c.name, '') || ' ' || coalesce(c.description, '')), \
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
