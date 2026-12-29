//! Analytics, process map, audit log and document extraction (spec §6.9, §6.10, §6.13).

use axa::prelude::*;
use enterprise_service_management_domain::{analytics, extract};
use serde::Deserialize;
use serde_json::{Value, json};

use super::invalid;
use crate::{
    audit,
    auth::{Caller, forbidden},
    db,
};

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/api")
        .add("/analytics/summary", get(summary))
        .add("/analytics/process", get(process))
        .add("/audit", get(log))
        .add("/audit/verify", get(verify))
        .add("/documents/extract", post(documents))
}

fn staff(caller: &Caller) -> Result<()> {
    if caller.departments.is_empty() && !caller.admin {
        return forbidden("staff only");
    }
    Ok(())
}

/// Figures per department the caller may see: their own, and for an administrator the unrestricted ones.
async fn summary(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    staff(&caller)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let cases: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('department', d.key, 'open', c.resolved_at IS NULL, \
           'seconds', extract(epoch FROM c.resolved_at - c.created_at)::bigint, \
           'breached', EXISTS (SELECT 1 FROM escalations e WHERE e.case_id = c.id AND e.level = 'breach'), \
           'targeted', c.response_due IS NOT NULL, 'rating', s.rating) \
         FROM cases c JOIN departments d ON d.id = c.department_id \
         LEFT JOIN case_satisfaction s ON s.case_id = c.id \
         WHERE $1::jsonb ? d.key OR ($2 AND NOT d.restricted) ORDER BY d.key",
    )
    .bind(caller.departments_json())
    .bind(caller.admin)
    .fetch_all(&mut *tx)
    .await?;
    let departments: Vec<Value> = cases
        .chunk_by(|a, b| a["department"] == b["department"])
        .map(|group| {
            let count = |k: &str| group.iter().filter(|c| c[k] == true).count();
            let times: Vec<i64> = group.iter().filter_map(|c| c["seconds"].as_i64()).collect();
            let ratings: Vec<u8> = group
                .iter()
                .filter_map(|c| c["rating"].as_u64().and_then(|r| u8::try_from(r).ok()))
                .collect();
            let sat = analytics::satisfaction(&ratings);
            json!({
                "department": group.first().map(|c| c["department"].clone()),
                "total": group.len(), "open": count("open"), "breached": count("breached"),
                "with_targets": count("targeted"),
                "median_resolve_seconds": analytics::percentile(&times, 50),
                "p90_resolve_seconds": analytics::percentile(&times, 90),
                "satisfaction_responses": sat.map(|(n, _)| n),
                "satisfaction_average": sat.map(|(_, avg)| avg),
            })
        })
        .collect();
    let (asked, helped, unhelped): (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE helped), count(*) FILTER (WHERE NOT helped) FROM deflections",
    )
    .fetch_one(&mut *tx)
    .await?;
    format::json(
        json!({"departments": departments, "assistant": {"asked": asked, "helped": helped, "not_helped": unhelped}}),
    )
}

async fn process(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    staff(&caller)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let rows: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT e.case_id::text, e.status, extract(epoch FROM e.at)::bigint FROM case_events e \
         JOIN cases c ON c.id = e.case_id JOIN departments d ON d.id = c.department_id \
         WHERE $1::jsonb ? d.key OR ($2 AND NOT d.restricted) ORDER BY e.id",
    )
    .bind(caller.departments_json())
    .bind(caller.admin)
    .fetch_all(&mut *tx)
    .await?;
    format::json(analytics::process_map(rows))
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    after: i64,
}

/// The log holds ids and states, never case content, so an administrator may read all of it.
async fn log(
    State(ctx): State<AppContext>,
    caller: Caller,
    Query(page): Query<Page>,
) -> Result<Response> {
    caller.require_admin()?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let entries: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(a) - 'tenant' FROM audit_log a WHERE seq > $1 ORDER BY seq LIMIT 200",
    )
    .bind(page.after)
    .fetch_all(&mut *tx)
    .await?;
    format::json(entries)
}

async fn verify(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    caller.require_admin()?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    format::json(match audit::verify(&mut tx).await? {
        Ok(entries) => json!({"intact": true, "entries": entries}),
        Err(seq) => json!({"intact": false, "first_bad_seq": seq}),
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    text: String,
}

/// Reads fields from the text of a document. Nothing is stored.
async fn documents(caller: Caller, Json(doc): Json<Document>) -> Result<Response> {
    staff(&caller)?;
    if doc.text.len() > extract::MAX_TEXT {
        return invalid("the document is too long");
    }
    format::json(json!({"fields": extract::extract(&doc.text)}))
}
