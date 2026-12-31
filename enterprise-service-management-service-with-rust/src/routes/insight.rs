//! Analytics, process map, audit log and document extraction (spec §6.9, §6.10, §6.13).

use std::fmt::Write as _;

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
        .add("/analytics/trends", get(trends))
        .add("/analytics/export", get(export_summary))
        .add("/analytics/language-parity", get(language_parity))
        .add("/audit", get(log))
        .add("/audit/verify", get(verify))
        .add("/audit/anchor", get(anchor))
        .add("/compliance/dsar/{subject}", get(dsar_export))
        .add("/compliance/rotate-secrets", post(rotate_secrets))
        .add("/documents/extract", post(documents))
        .add("/documents/extract/upload", post(documents_upload))
}

fn staff(caller: &Caller) -> Result<()> {
    if caller.departments.is_empty() && !caller.admin {
        return forbidden("staff only");
    }
    Ok(())
}

async fn department_metrics(tx: &mut db::Tx, caller: &Caller) -> Result<Vec<Value>> {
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
    .fetch_all(&mut **tx)
    .await?;
    Ok(cases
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
        .collect())
}

/// Figures per department the caller may see: their own, and for an administrator the unrestricted ones.
async fn summary(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    staff(&caller)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let departments = department_metrics(&mut tx, &caller).await?;
    let (asked, helped, unhelped): (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE helped), count(*) FILTER (WHERE NOT helped) FROM deflections",
    )
    .fetch_one(&mut *tx)
    .await?;
    format::json(
        json!({"departments": departments, "assistant": {"asked": asked, "helped": helped, "not_helped": unhelped}}),
    )
}

#[derive(Deserialize)]
struct TrendQuery {
    days: Option<i32>,
    bucket: Option<String>,
}

/// Time-series intake/resolution/breach counts and cross-department task handoff latency.
async fn trends(
    State(ctx): State<AppContext>,
    caller: Caller,
    Query(q): Query<TrendQuery>,
) -> Result<Response> {
    staff(&caller)?;
    let days = q.days.unwrap_or(30);
    if !(1..=365).contains(&days) {
        return invalid("days must be between 1 and 365");
    }
    let bucket = match q.bucket.as_deref().unwrap_or("week") {
        "day" => "day",
        "week" => "week",
        _ => return invalid("bucket must be day or week"),
    };
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let series: Vec<Value> = sqlx::query_scalar(
        // Each event counts on the day it happened, so a case opened before the window can still be
        // resolved or breached within it.
        "WITH seen AS ( \
           SELECT c.id, c.created_at, c.resolved_at \
           FROM cases c JOIN departments d ON d.id = c.department_id \
           WHERE $1::jsonb ? d.key OR ($2 AND NOT d.restricted) \
         ), events (at, opened, resolved, breached) AS ( \
           SELECT created_at, 1, 0, 0 FROM seen \
           UNION ALL \
           SELECT resolved_at, 0, 1, 0 FROM seen WHERE resolved_at IS NOT NULL \
           UNION ALL \
           SELECT min(e.at), 0, 0, 1 FROM seen JOIN escalations e ON e.case_id = seen.id \
           WHERE e.level = 'breach' GROUP BY seen.id \
         ) \
         SELECT jsonb_build_object('period', period, 'opened', opened, 'resolved', resolved, 'breached', breached) \
         FROM ( \
           SELECT to_char(date_trunc($3, at AT TIME ZONE 'UTC'), 'YYYY-MM-DD') AS period, \
             sum(opened) AS opened, sum(resolved) AS resolved, sum(breached) AS breached \
           FROM events WHERE at >= now() - make_interval(days => $4) \
           GROUP BY 1 \
         ) s ORDER BY period",
    )
    .bind(caller.departments_json())
    .bind(caller.admin)
    .bind(bucket)
    .bind(days)
    .fetch_all(&mut *tx)
    .await?;

    let handoff_rows: Vec<(String, i64, bool, bool)> = sqlx::query_as(
        "SELECT td.key, GREATEST(0, extract(epoch FROM t.completed_at - coalesce(t.ready_at, c.created_at))::bigint), \
           t.ola_due_at IS NOT NULL, \
           (t.ola_due_at IS NOT NULL AND t.completed_at > t.ola_due_at) \
         FROM tasks t JOIN cases c ON c.id = t.case_id \
         JOIN departments cd ON cd.id = c.department_id \
         JOIN departments td ON td.id = t.department_id \
         WHERE ($1::jsonb ? cd.key OR ($2 AND NOT cd.restricted)) \
           AND t.completed_at IS NOT NULL \
           AND c.created_at >= now() - make_interval(days => $3) \
         ORDER BY td.key",
    )
    .bind(caller.departments_json())
    .bind(caller.admin)
    .bind(days)
    .fetch_all(&mut *tx)
    .await?;

    let handoffs: Vec<Value> = handoff_rows
        .chunk_by(|a, b| a.0 == b.0)
        .map(|group| {
            let times: Vec<i64> = group.iter().map(|(_, s, _, _)| *s).collect();
            let ola_targeted = group.iter().filter(|(_, _, t, _)| *t).count();
            let ola_breached = group.iter().filter(|(_, _, _, b)| *b).count();
            json!({
                "department": group[0].0,
                "tasks_completed": group.len(),
                "median_seconds": analytics::percentile(&times, 50),
                "ola_targeted": ola_targeted,
                "ola_breached": ola_breached,
            })
        })
        .collect();
    format::json(json!({"days": days, "bucket": bucket, "series": series, "handoffs": handoffs}))
}

#[derive(Deserialize)]
struct ExportQuery {
    format: Option<String>,
}

/// Export department summary metrics as CSV or JSON, respecting restricted-department
/// visibility and small-group satisfaction suppression.
async fn export_summary(
    State(ctx): State<AppContext>,
    caller: Caller,
    Query(q): Query<ExportQuery>,
) -> Result<Response> {
    staff(&caller)?;
    let fmt = match q.format.as_deref().unwrap_or("csv") {
        "csv" => "csv",
        "json" => "json",
        _ => return invalid("format must be csv or json"),
    };
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let departments = department_metrics(&mut tx, &caller).await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "analytics.exported",
        fmt,
        json!({"departments": departments.len()}),
    )
    .await?;
    tx.commit().await?;
    if fmt == "json" {
        return format::json(json!({"departments": departments}));
    }
    let mut csv = String::from(
        "department,total,open,with_targets,breached,median_resolve_seconds,p90_resolve_seconds,satisfaction_responses,satisfaction_average\n",
    );
    for d in &departments {
        let cell = |k: &str| match &d[k] {
            Value::Null => String::new(),
            Value::String(s) => s.replace(['"', ',', '\n', '\r'], " "),
            other => other.to_string(),
        };
        let _ = writeln!(
            csv,
            "{},{},{},{},{},{},{},{},{}",
            cell("department"),
            cell("total"),
            cell("open"),
            cell("with_targets"),
            cell("breached"),
            cell("median_resolve_seconds"),
            cell("p90_resolve_seconds"),
            cell("satisfaction_responses"),
            cell("satisfaction_average"),
        );
    }
    Ok(axum::response::IntoResponse::into_response((
        [
            (axum::http::header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                axum::http::header::CONTENT_DISPOSITION,
                "attachment; filename=\"esm-analytics.csv\"",
            ),
        ],
        csv,
    )))
}

/// Audit-ready response/resolution parity metrics by case language with small-group
/// suppression (k >= 5) and restricted-department visibility enforcement.
async fn language_parity(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    staff(&caller)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object( \
           'language', c.language, \
           'breached', EXISTS (SELECT 1 FROM escalations e WHERE e.case_id = c.id AND e.level = 'breach'), \
           'response_seconds', extract(epoch FROM c.first_response_at - c.created_at)::bigint, \
           'resolve_seconds', extract(epoch FROM c.resolved_at - c.created_at)::bigint) \
         FROM cases c JOIN departments d ON d.id = c.department_id \
         WHERE $1::jsonb ? d.key OR ($2 AND NOT d.restricted) \
         ORDER BY c.language",
    )
    .bind(caller.departments_json())
    .bind(caller.admin)
    .fetch_all(&mut *tx)
    .await?;

    let languages: Vec<Value> = rows
        .chunk_by(|a, b| a["language"] == b["language"])
        .map(|group| {
            let lang = group[0]["language"].clone();
            let total = group.len();
            if total < analytics::MIN_SURVEY_GROUP {
                return json!({
                    "language": lang,
                    "suppressed": true,
                    "total": null,
                    "breached": null,
                    "median_response_seconds": null,
                    "median_resolve_seconds": null,
                });
            }
            let breached = group.iter().filter(|c| c["breached"] == true).count();
            let resp: Vec<i64> = group
                .iter()
                .filter_map(|c| c["response_seconds"].as_i64())
                .collect();
            let res: Vec<i64> = group
                .iter()
                .filter_map(|c| c["resolve_seconds"].as_i64())
                .collect();
            json!({
                "language": lang,
                "suppressed": false,
                "total": total,
                "breached": breached,
                "median_response_seconds": analytics::percentile(&resp, 50),
                "median_resolve_seconds": analytics::percentile(&res, 50),
            })
        })
        .collect();
    format::json(json!({"languages": languages}))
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

/// The log holds ids and states, never case content, so an administrator may read it. Who did what
/// on the cases of a restricted department is for its members: to others such an entry has no actor
/// or detail. An entry hidden without a salt also loses its hash, as does every entry after it up to
/// the next salted one, from which the hidden words could otherwise be guessed and checked. The
/// stored log is untouched.
async fn log(
    State(ctx): State<AppContext>,
    caller: Caller,
    Query(page): Query<Page>,
) -> Result<Response> {
    caller.require_admin()?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let entries: Vec<Value> = sqlx::query_scalar(
        "WITH hidden AS MATERIALIZED (SELECT * FROM audit_hidden($2::jsonb, $3)) \
         SELECT to_jsonb(a) - 'tenant' \
           || CASE WHEN EXISTS (SELECT 1 FROM hidden h WHERE h.seq = a.seq) \
              THEN '{\"actor\": \"[restricted]\", \"detail\": {\"redacted\": true}}'::jsonb \
              WHEN a.detail ? 'salt' \
              THEN jsonb_build_object('detail', a.detail - 'salt', 'salt', a.detail -> 'salt') \
              ELSE '{}' END \
           || CASE WHEN (SELECT NOT h.salted FROM hidden h WHERE h.seq <= a.seq ORDER BY h.seq DESC LIMIT 1) \
              THEN '{\"hash\": null}'::jsonb ELSE '{}' END \
           || CASE WHEN (SELECT NOT h.salted FROM hidden h WHERE h.seq < a.seq ORDER BY h.seq DESC LIMIT 1) \
              THEN '{\"prev_hash\": null}'::jsonb ELSE '{}' END \
         FROM audit_log a WHERE a.seq > $1 ORDER BY a.seq LIMIT 200",
    )
    .bind(page.after)
    .bind(caller.departments_json())
    .bind(&caller.sub)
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

/// Returns the immutable tail digest of the tenant's hash-chained audit log for external
/// off-host WORM / transparency anchoring (spec §12).
async fn anchor(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    caller.require_admin()?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log")
        .fetch_one(&mut *tx)
        .await?;
    let tail: Option<(i64, String, i64)> =
        sqlx::query_as("SELECT seq, hash, at_micros FROM audit_log ORDER BY seq DESC LIMIT 1")
            .fetch_optional(&mut *tx)
            .await?;
    let (last_seq, tail_hash, last_at_micros) = tail.unwrap_or((0, String::new(), 0));
    // As in the log itself: a tail hash that would let a hidden entry be guessed is withheld.
    let guessable: Option<bool> = sqlx::query_scalar(
        "SELECT NOT salted FROM audit_hidden($1::jsonb, $2) ORDER BY seq DESC LIMIT 1",
    )
    .bind(caller.departments_json())
    .bind(&caller.sub)
    .fetch_optional(&mut *tx)
    .await?;
    let tail_hash = (guessable != Some(true)).then_some(tail_hash);
    format::json(json!({
        "tenant": caller.tenant,
        "entries": count,
        "last_seq": last_seq,
        "tail_hash": tail_hash,
        "last_at_micros": last_at_micros,
        "anchored_at": jiff::Timestamp::now().to_string(),
    }))
}

/// Subject-access (DSAR) export for one data subject. Strictly omits restricted-department
/// cases unless the administrator also belongs to that department, and names every such department
/// so that each can run its own export. Never includes internal notes.
async fn dsar_export(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(subject): Path<String>,
) -> Result<Response> {
    caller.require_admin()?;
    let subject = subject.trim();
    if subject.is_empty() || subject.chars().count() > 200 {
        return invalid("subject is required and at most 200 characters");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let profile: Option<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(u) - 'tenant' FROM users u WHERE u.user_name = $1 LIMIT 1",
    )
    .bind(subject)
    .fetch_optional(&mut *tx)
    .await?;
    let cases: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object( \
           'id', c.id, 'number', c.number, 'department', d.key, 'kind', c.kind, \
           'status', c.status, 'priority', c.priority, 'subject', c.subject, \
           'description', c.description, 'form_data', c.form_data, \
           'language', c.language, 'created_at', c.created_at, 'resolved_at', c.resolved_at, \
           'public_comments', coalesce(( \
             SELECT jsonb_agg(jsonb_build_object('author', m.author, 'body', m.body, 'created_at', m.created_at) ORDER BY m.created_at) \
             FROM comments m WHERE m.case_id = c.id AND NOT m.internal \
           ), '[]'::jsonb), \
           'attachments', coalesce(( \
             SELECT jsonb_agg(jsonb_build_object('id', att.id, 'filename', att.filename, 'content_type', att.content_type, 'size_bytes', att.size_bytes, 'sha256', att.sha256, 'created_at', att.created_at) ORDER BY att.created_at) \
             FROM attachments att WHERE att.case_id = c.id \
           ), '[]'::jsonb)) \
         FROM cases c JOIN departments d ON d.id = c.department_id \
         WHERE c.requester = $1 AND ($2::jsonb ? d.key OR NOT d.restricted) \
         ORDER BY c.number",
    )
    .bind(subject)
    .bind(caller.departments_json())
    .fetch_all(&mut *tx)
    .await?;
    // Which departments were not searched says nothing about this person. How many of their cases
    // are there, or that there are any, would.
    let not_searched: Vec<String> = sqlx::query_scalar(
        "SELECT key FROM departments WHERE restricted AND NOT ($1::jsonb ? key) ORDER BY key",
    )
    .bind(caller.departments_json())
    .fetch_all(&mut *tx)
    .await?;
    let audit_events_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE actor = $1 \
         AND seq NOT IN (SELECT seq FROM audit_hidden($2::jsonb, $3))",
    )
    .bind(subject)
    .bind(caller.departments_json())
    .bind(&caller.sub)
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "compliance.dsar_exported",
        subject,
        json!({"cases": cases.len()}),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({
        "subject": subject,
        "exported_at": jiff::Timestamp::now().to_string(),
        "profile": profile,
        "cases": cases,
        "restricted_departments_omitted": not_searched,
        "audit_events_count": audit_events_count,
    }))
}

/// Re-encrypts stored webhook, federation peer, and connector signing secrets under the current
/// `ESM_SECRET_KEY` (reading legacy plaintext or `ESM_SECRET_KEY_PREVIOUS`).
async fn rotate_secrets(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    caller.require_admin()?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let Some(summary) = crate::secrets::rotate_configured_in_tx(&mut tx, &caller.tenant).await?
    else {
        return invalid(
            "ESM_SECRET_KEY or ESM_SECRET_KEY_FILE must be configured to rotate secrets",
        );
    };
    audit::record(
        &mut tx,
        &caller.sub,
        "compliance.secrets_rotated",
        &caller.tenant,
        json!({
            "webhooks": summary.webhooks,
            "federation_peers": summary.federation_peers,
            "connectors": summary.connectors,
            "ai_policies": summary.ai_policies,
        }),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({
        "webhooks": summary.webhooks,
        "federation_peers": summary.federation_peers,
        "connectors": summary.connectors,
        "ai_policies": summary.ai_policies,
    }))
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DocumentUpload {
    filename: String,
    content_type: String,
    data_base64: String,
}

/// The operator's OCR sidecar, if one is configured.
fn ocr_url() -> Option<String> {
    std::env::var("ESM_OCR_URL")
        .ok()
        .map(|url| url.trim().to_owned())
        .filter(|url| !url.is_empty())
}

/// Addresses a sidecar beside the service may have. Link-local is left out: it holds the cloud
/// metadata service.
const SIDECAR_NETS: [&str; 7] = [
    "127.0.0.0/8",
    "10.0.0.0/8",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "100.64.0.0/10",
    "::1/128",
    "fc00::/7",
];

/// A client for that one URL: its host only, on a public or a sidecar address, no redirects. In
/// production, plain HTTP must not leave the private network.
async fn ocr_client(
    url: &str,
    production: bool,
) -> std::result::Result<axa::http_client::Client, &'static str> {
    use axa::http_client::{Client, Net, is_public, reqwest::Url};

    let parsed = Url::parse(url).map_err(|_| "ocr_failed")?;
    let host = parsed.host_str().ok_or("ocr_failed")?;
    if production && parsed.scheme() != "https" {
        let port = parsed.port_or_known_default().unwrap_or(80);
        let mut addresses = tokio::net::lookup_host((host.trim_matches(['[', ']']), port))
            .await
            .map_err(|_| "ocr_failed")?;
        if addresses.any(|address| is_public(address.ip())) {
            return Err("ocr_insecure");
        }
    }
    Client::builder()
        .allow_hosts([host])
        .allow_nets(
            SIDECAR_NETS
                .iter()
                .filter_map(|net| net.parse::<Net>().ok()),
        )
        .max_redirects(0)
        .build()
        .map_err(|_| "ocr_failed")
}

/// The text the sidecar at `url` reads from a document.
async fn read_with_ocr(
    url: &str,
    production: bool,
    filename: &str,
    content_type: &str,
    data_base64: &str,
) -> Result<String> {
    let failed = |code: &str, why: &str| {
        Error::CustomError(
            axum::http::StatusCode::BAD_GATEWAY,
            axa::error::ErrorDetail::new(code, why),
        )
    };
    let client = ocr_client(url, production).await.map_err(|code| {
        tracing::warn!(%code, "OCR sidecar refused");
        failed(code, "OCR sidecar may not be reached")
    })?;
    call_ocr_sidecar(&client, url, filename, content_type, data_base64)
        .await
        .map_err(|why| {
            tracing::warn!(%why, "OCR sidecar failed");
            failed("ocr_failed", "OCR sidecar failed")
        })
}

async fn call_ocr_sidecar(
    client: &axa::http_client::Client,
    url: &str,
    filename: &str,
    content_type: &str,
    data_base64: &str,
) -> std::result::Result<String, String> {
    let response = client
        .post(url)
        .map_err(|e| e.to_string())?
        .header("content-type", "application/json")
        .body(
            json!({
                "filename": filename,
                "content_type": content_type,
                "data_base64": data_base64,
            })
            .to_string(),
        )
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let ok = response.error_for_status().map_err(|e| e.to_string())?;
    let body: Value = ok.json().await.map_err(|e| e.to_string())?;
    body["text"]
        .as_str()
        .map(ToOwned::to_owned)
        .ok_or_else(|| "OCR sidecar did not return a text field".to_owned())
}

/// A PDF's own text; the sidecar's when that text holds none of the fields, as for a scan that
/// carries only a stamp.
async fn read_pdf(
    filename: &str,
    content_type: &str,
    data_base64: &str,
    bytes: Vec<u8>,
    production: bool,
) -> Result<(&'static str, String)> {
    let own = tokio::task::spawn_blocking(move || extract::extract_pdf_text(&bytes))
        .await
        .map_err(Error::wrap)?;
    let Some(url) = ocr_url().filter(|_| extract::extract(&own).is_empty()) else {
        return Ok(("pdf", own));
    };
    match read_with_ocr(&url, production, filename, content_type, data_base64).await {
        Ok(text) if !text.trim().is_empty() => Ok(("ocr", text)),
        Ok(_) => Ok(("pdf", own)),
        // A sidecar failure loses nothing when the document had text of its own.
        Err(_) if !own.is_empty() => Ok(("pdf", own)),
        Err(error) => Err(error),
    }
}

async fn extract_uploaded_text(
    filename: &str,
    content_type: &str,
    data_base64: &str,
    bytes: Vec<u8>,
    production: bool,
) -> Result<(&'static str, String)> {
    match content_type {
        "text/plain" | "text/csv" => {
            let s = String::from_utf8(bytes).map_err(|_| {
                Error::CustomError(
                    axum::http::StatusCode::UNPROCESSABLE_ENTITY,
                    axa::error::ErrorDetail::new("invalid", "text/csv upload must be valid UTF-8"),
                )
            })?;
            Ok(("text", s))
        }
        "application/pdf" => {
            if !bytes.starts_with(b"%PDF-") {
                return invalid("PDF upload must start with %PDF- header");
            }
            read_pdf(filename, content_type, data_base64, bytes, production).await
        }
        "image/png" | "image/jpeg" | "image/webp" => {
            let Some(url) = ocr_url() else {
                return invalid(
                    "image OCR requires ESM_OCR_URL to be configured; upload a text, CSV, or text-based PDF",
                );
            };
            let text = read_with_ocr(&url, production, filename, content_type, data_base64);
            Ok(("ocr", text.await?))
        }
        _ => invalid(
            "unsupported content_type; allowed: text/plain, text/csv, application/pdf, or images with ESM_OCR_URL",
        ),
    }
}

/// Extracts fields from an uploaded text, CSV, or PDF document (with optional `ESM_OCR_URL`
/// sidecar fallback for scanned PDFs/images). Bytes are discarded immediately and never stored.
async fn documents_upload(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(doc): Json<DocumentUpload>,
) -> Result<Response> {
    use base64::Engine as _;

    staff(&caller)?;
    let filename = doc.filename.trim();
    if filename.is_empty() || filename.len() > 200 {
        return invalid("filename is required (at most 200 characters)");
    }
    let content_type = doc.content_type.trim().to_ascii_lowercase();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(doc.data_base64.trim())
        .map_err(|_| {
            Error::CustomError(
                axum::http::StatusCode::UNPROCESSABLE_ENTITY,
                axa::error::ErrorDetail::new("invalid", "data_base64 is not valid base64"),
            )
        })?;
    if bytes.is_empty() || bytes.len() > super::attachments::MAX_BYTES {
        return invalid("document upload must be between 1 byte and 1,499,000 bytes");
    }
    let production = ctx.environment.is_production_like();
    let (source, mut text) =
        extract_uploaded_text(filename, &content_type, &doc.data_base64, bytes, production).await?;
    if text.len() > extract::MAX_TEXT {
        text.truncate(text.floor_char_boundary(extract::MAX_TEXT));
    }
    let extracted_chars = text.chars().count();
    format::json(json!({
        "source": source,
        "extracted_chars": extracted_chars,
        "fields": extract::extract(&text),
    }))
}
