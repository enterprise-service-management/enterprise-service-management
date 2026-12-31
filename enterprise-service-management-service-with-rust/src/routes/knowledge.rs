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
        .add("/knowledge/{id}/feedback", post(article_feedback))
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
    #[serde(default)]
    stale: bool,
}

/// A draft of a restricted department is for its members only: it may carry a case's words, and
/// administration grants no sight of those.
pub(super) fn hidden_draft(
    caller: &Caller,
    published: bool,
    restricted: bool,
    department: Option<&str>,
) -> bool {
    !published && restricted && !department.is_some_and(|d| caller.works_in(d))
}

fn parse_review_date(raw: Option<&str>) -> Result<Option<String>> {
    let Some(text) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    text.parse::<jiff::civil::Date>().map_err(|_| {
        Error::CustomError(
            axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            axa::error::ErrorDetail::new("invalid", "review_due_at must be YYYY-MM-DD"),
        )
    })?;
    Ok(Some(text.to_owned()))
}

async fn articles(
    State(ctx): State<AppContext>,
    caller: Caller,
    Query(filter): Query<ArticleFilter>,
) -> Result<Response> {
    if (filter.all || filter.stale) && caller.departments.is_empty() && !caller.admin {
        return forbidden("staff only");
    }
    let (limit, offset) = super::Page {
        limit: filter.limit,
        offset: filter.offset,
    }
    .bounds(500)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(a) - 'tenant' - 'source_case_id' FROM knowledge_articles a \
         LEFT JOIN departments d ON d.id = a.department_id \
         WHERE (a.published OR ($1 AND ((d.key IS NOT NULL AND $3::jsonb ? d.key) \
                OR ($2 AND NOT COALESCE(d.restricted, false))))) \
           AND (NOT $4 OR (a.review_due_at IS NOT NULL AND a.review_due_at <= CURRENT_DATE \
                AND ($2 OR (d.key IS NOT NULL AND $3::jsonb ? d.key)))) \
         ORDER BY a.title, a.id LIMIT $5 OFFSET $6",
    )
    .bind(filter.all)
    .bind(caller.admin)
    .bind(caller.departments_json())
    .bind(filter.stale)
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
    #[serde(default)]
    review_due_at: Option<String>,
    #[serde(default)]
    secondary_title: Option<String>,
    #[serde(default)]
    secondary_body: Option<String>,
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
    let review_due = parse_review_date(a.review_due_at.as_deref())?;
    let sec_title = a
        .secondary_title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let sec_body = a
        .secondary_body
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let department = department_id(&mut tx, &a.department).await?;
    let id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO knowledge_articles \
           (department_id, title, body, review_due_at, secondary_title, secondary_body, translation_stale) \
         VALUES ($1, $2, $3, $4::date, $5, $6, false) RETURNING id",
    )
    .bind(department)
    .bind(&a.title)
    .bind(&a.body)
    .bind(review_due)
    .bind(sec_title)
    .bind(sec_body)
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
    #[serde(default)]
    review_due_at: Sent,
    #[serde(default)]
    secondary_title: Sent,
    #[serde(default)]
    secondary_body: Sent,
}

/// An optional field of an edit, which may be left out or sent, even as `null`.
#[derive(Default)]
enum Sent {
    /// Left out: keep what is stored.
    #[default]
    Absent,
    /// Sent: blank or `null` clears it.
    Value(Option<String>),
}

impl<'de> Deserialize<'de> for Sent {
    fn deserialize<D: serde::Deserializer<'de>>(value: D) -> std::result::Result<Self, D::Error> {
        Option::deserialize(value).map(Self::Value)
    }
}

/// The translation after an edit.
fn next_secondary(sent: &Sent, stored: Option<&String>) -> Option<String> {
    match sent {
        Sent::Value(value) => value
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        Sent::Absent => stored.cloned(),
    }
}

#[derive(sqlx::FromRow)]
struct ExistingArticle {
    department_id: Option<uuid::Uuid>,
    department_key: Option<String>,
    restricted: bool,
    title: String,
    body: String,
    published: bool,
    review_due_at: Option<String>,
    secondary_title: Option<String>,
    secondary_body: Option<String>,
    translation_stale: bool,
}

/// The article locked for an edit; `404` also for a draft this caller may not know of.
async fn editable_article(
    tx: &mut sqlx::PgConnection,
    caller: &Caller,
    id: uuid::Uuid,
) -> Result<ExistingArticle> {
    let existing: Option<ExistingArticle> = sqlx::query_as(
        "SELECT a.department_id, d.key AS department_key, \
           COALESCE(d.restricted, false) AS restricted, a.title, a.body, a.published, \
           to_char(a.review_due_at, 'YYYY-MM-DD') AS review_due_at, \
           a.secondary_title, a.secondary_body, a.translation_stale \
         FROM knowledge_articles a LEFT JOIN departments d ON d.id = a.department_id \
         WHERE a.id = $1 FOR UPDATE OF a",
    )
    .bind(id)
    .fetch_optional(tx)
    .await?;
    let Some(existing) = existing else {
        return Err(Error::NotFound);
    };
    let department = existing.department_key.as_deref();
    if hidden_draft(caller, existing.published, existing.restricted, department) {
        return Err(Error::NotFound);
    }
    Ok(existing)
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
    let review_due = match &a.review_due_at {
        Sent::Value(date) => Some(parse_review_date(date.as_deref())?),
        Sent::Absent => None,
    };
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let existing = editable_article(&mut tx, &caller, id).await?;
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
    let next_review = review_due.unwrap_or_else(|| existing.review_due_at.clone());
    let next_sec_title = next_secondary(&a.secondary_title, existing.secondary_title.as_ref());
    let next_sec_body = next_secondary(&a.secondary_body, existing.secondary_body.as_ref());
    let primary_changed = existing.title != title || existing.body != body;
    let secondary_changed =
        existing.secondary_title != next_sec_title || existing.secondary_body != next_sec_body;
    let has_secondary = next_sec_title.is_some() || next_sec_body.is_some();
    let next_stale = if secondary_changed {
        false
    } else if primary_changed && has_secondary {
        true
    } else {
        existing.translation_stale
    };
    let changed = existing.department_id != Some(department)
        || primary_changed
        || existing.published != published
        || existing.review_due_at != next_review
        || secondary_changed
        || existing.translation_stale != next_stale;
    if changed {
        sqlx::query(
            "UPDATE knowledge_articles \
             SET department_id = $2, title = $3, body = $4, published = $5, review_due_at = $6::date, \
               secondary_title = $7, secondary_body = $8, translation_stale = $9 \
             WHERE id = $1",
        )
        .bind(id)
        .bind(department)
        .bind(title)
        .bind(body)
        .bind(published)
        .bind(next_review)
        .bind(next_sec_title)
        .bind(next_sec_body)
        .bind(next_stale)
        .execute(&mut *tx)
        .await?;
        audit::record(
            &mut tx,
            &caller.sub,
            "article.updated",
            &id.to_string(),
            json!({"department": a.department, "published": published, "translation_stale": next_stale}),
        )
        .await?;
    }
    tx.commit().await?;
    format::empty_json()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArticleFeedbackInput {
    helpful: bool,
}

async fn article_feedback(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
    Json(input): Json<ArticleFeedbackInput>,
) -> Result<Response> {
    let id = parse_id(&id)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let visible: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM knowledge_articles WHERE id = $1 AND published)",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if !visible {
        return Err(Error::NotFound);
    }
    sqlx::query(
        "INSERT INTO knowledge_feedback (article_id, voter, helpful) VALUES ($1, $2, $3) \
         ON CONFLICT (tenant, article_id, voter) DO UPDATE SET helpful = EXCLUDED.helpful, recorded_at = now()",
    )
    .bind(id)
    .bind(&caller.sub)
    .bind(input.helpful)
    .execute(&mut *tx)
    .await?;
    let (yes, no): (i32, i32) = sqlx::query_as(
        "UPDATE knowledge_articles SET \
           helpful_yes = (SELECT count(*)::int FROM knowledge_feedback WHERE article_id = $1 AND helpful), \
           helpful_no = (SELECT count(*)::int FROM knowledge_feedback WHERE article_id = $1 AND NOT helpful) \
         WHERE id = $1 RETURNING helpful_yes, helpful_no",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "article.feedback",
        &id.to_string(),
        json!({"helpful": input.helpful}),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({"helpful_yes": yes, "helpful_no": no}))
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
