//! Knowledge articles and the self-service assistant (spec §6.2).

use axa::prelude::*;
use enterprise_service_management_domain::deflect;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{admin::department_id, id as parse_id, invalid};
use crate::{
    audit,
    auth::{Caller, forbidden},
    db,
};

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/api")
        .add("/knowledge", get(articles).post(add))
        .add("/knowledge/{id}", put(edit))
        .add("/assist", post(assist))
        .add("/assist/{id}/feedback", post(feedback))
}

#[derive(Deserialize)]
struct ArticleFilter {
    limit: Option<u32>,
    #[serde(default)]
    offset: u32,
    #[serde(default)]
    all: bool,
}

async fn articles(
    State(ctx): State<AppContext>,
    caller: Caller,
    Query(filter): Query<ArticleFilter>,
) -> Result<Response> {
    if filter.all && caller.departments.is_empty() && !caller.admin {
        return forbidden("staff only");
    }
    let (limit, offset) = super::Page {
        limit: filter.limit,
        offset: filter.offset,
    }
    .bounds(500)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(a) - 'tenant' FROM knowledge_articles a \
         LEFT JOIN departments d ON d.id = a.department_id \
         WHERE a.published OR ($1 AND ($2 OR (d.key IS NOT NULL AND $3::jsonb ? d.key))) \
         ORDER BY a.title, a.id LIMIT $4 OFFSET $5",
    )
    .bind(filter.all)
    .bind(caller.admin)
    .bind(caller.departments_json())
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *tx)
    .await?;
    format::json(rows)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Article {
    title: String,
    body: String,
    department: String,
}

/// An article is written by its department's staff, and is readable by the whole tenant.
async fn add(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(a): Json<Article>,
) -> Result<Response> {
    if !caller.works_in(&a.department) && !caller.admin {
        return forbidden("only the department's staff write its articles");
    }
    if a.title.trim().is_empty() || a.body.trim().is_empty() {
        return invalid("title and body are required");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let department = department_id(&mut tx, &a.department).await?;
    let id: uuid::Uuid = sqlx::query_scalar("INSERT INTO knowledge_articles (department_id, title, body) VALUES ($1, $2, $3) RETURNING id")
        .bind(department)
        .bind(&a.title)
        .bind(&a.body)
        .fetch_one(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "article.created",
        &id.to_string(),
        json!({"department": a.department}),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({"id": id}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArticleUpdate {
    title: String,
    body: String,
    department: String,
    published: Option<bool>,
}

#[derive(sqlx::FromRow)]
struct ExistingArticle {
    department_id: Option<uuid::Uuid>,
    department_key: Option<String>,
    title: String,
    body: String,
    published: bool,
}

/// Edits, unpublishes or republishes an existing article.
async fn edit(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
    Json(a): Json<ArticleUpdate>,
) -> Result<Response> {
    let id = parse_id(&id)?;
    let (title, body) = (a.title.trim(), a.body.trim());
    if title.is_empty() || body.is_empty() {
        return invalid("title and body are required");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let existing: Option<ExistingArticle> = sqlx::query_as(
        "SELECT a.department_id, d.key AS department_key, a.title, a.body, a.published \
         FROM knowledge_articles a LEFT JOIN departments d ON d.id = a.department_id \
         WHERE a.id = $1 FOR UPDATE OF a",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(existing) = existing else {
        return Err(Error::NotFound);
    };
    let can_edit_old = caller.admin
        || existing
            .department_key
            .as_deref()
            .is_some_and(|d| caller.works_in(d));
    let can_edit_new = caller.admin || caller.works_in(&a.department);
    if !can_edit_old || !can_edit_new {
        return forbidden("only the department's staff write its articles");
    }
    let department = department_id(&mut tx, &a.department).await?;
    let published = a.published.unwrap_or(existing.published);
    if (
        existing.department_id,
        existing.title.as_str(),
        existing.body.as_str(),
        existing.published,
    ) != (Some(department), title, body, published)
    {
        sqlx::query(
            "UPDATE knowledge_articles SET department_id = $2, title = $3, body = $4, published = $5 WHERE id = $1",
        )
        .bind(id)
        .bind(department)
        .bind(title)
        .bind(body)
        .bind(published)
        .execute(&mut *tx)
        .await?;
        audit::record(
            &mut tx,
            &caller.sub,
            "article.updated",
            &id.to_string(),
            json!({"department": a.department, "published": published}),
        )
        .await?;
    }
    tx.commit().await?;
    format::empty_json()
}

/// Articles and catalogue items that may answer `question`.
pub(super) async fn suggest(tx: &mut db::Tx, question: &str) -> Result<(Vec<Value>, Vec<Value>)> {
    let articles = db::rows(tx, "SELECT jsonb_build_object('id', id, 'title', title, 'body', body) FROM knowledge_articles WHERE published ORDER BY title", &[]).await?;
    let items = db::rows(tx, "SELECT jsonb_build_object('key', key, 'name', name, 'description', description) FROM catalogue_items WHERE active ORDER BY name", &[]).await?;
    let pick = |all: Vec<Value>, fields: [&str; 2]| {
        let texts: Vec<String> = all
            .iter()
            .map(|v| fields.map(|f| v[f].as_str().unwrap_or_default()).join(" "))
            .collect();
        deflect::rank(question, &texts, 0.3, 3)
            .into_iter()
            .filter_map(|(i, score)| {
                let mut v = all.get(i)?.clone();
                v["score"] = json!((score * 100.0).round() / 100.0);
                Some(v)
            })
            .collect::<Vec<_>>()
    };
    Ok((
        pick(articles, ["title", "body"]),
        pick(items, ["name", "description"]),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Question {
    message: String,
}

/// Answers a question in plain words with what the tenant has written. No language model is used.
async fn assist(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(q): Json<Question>,
) -> Result<Response> {
    if q.message.trim().is_empty() || q.message.len() > 2000 {
        return invalid("ask a question of up to 2000 characters");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (articles, items) = suggest(&mut tx, &q.message).await?;
    // The question itself is not kept: it may hold personal matters.
    let id: uuid::Uuid =
        sqlx::query_scalar("INSERT INTO deflections (asker) VALUES ($1) RETURNING id")
            .bind(&caller.sub)
            .fetch_one(&mut *tx)
            .await?;
    tx.commit().await?;
    format::json(json!({"id": id, "articles": articles, "catalogue": items}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Feedback {
    helped: bool,
}

async fn feedback(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
    Json(f): Json<Feedback>,
) -> Result<Response> {
    let id = parse_id(&id)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let changed = sqlx::query("UPDATE deflections SET helped = $2 WHERE id = $1 AND asker = $3")
        .bind(id)
        .bind(f.helped)
        .bind(&caller.sub)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if changed == 0 {
        return Err(Error::NotFound);
    }
    tx.commit().await?;
    format::empty_json()
}
