//! Scheduled recurring service requests and one-off expiry triggers (contracts, licences, right-to-work).

use axa::prelude::*;
use enterprise_service_management_domain::form::{self, Field};
use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::PgPool;

use super::{cases, id as parse_id, invalid};
use crate::{audit, auth::Caller, db};

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/api")
        .add("/schedules", get(list).post(add))
        .add("/schedules/{id}", delete(remove))
        .add("/schedules/run", post(run_now))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScheduleInput {
    catalogue_key: String,
    subject: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    form: Map<String, Value>,
    requester: String,
    #[serde(default)]
    interval_days: Option<i32>,
    next_run_at: String,
}

async fn list(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    caller.require_admin()?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(s) - 'tenant' FROM scheduled_requests s ORDER BY s.next_run_at, s.id LIMIT 500",
    )
    .fetch_all(&mut *tx)
    .await?;
    format::json(rows)
}

async fn add(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(input): Json<ScheduleInput>,
) -> Result<Response> {
    caller.require_admin()?;
    if input.subject.trim().is_empty() || input.subject.chars().count() > 200 {
        return invalid("subject is required and at most 200 characters");
    }
    if input.requester.trim().is_empty() || input.requester.chars().count() > 200 {
        return invalid("requester is required and at most 200 characters");
    }
    if let Some(days) = input.interval_days
        && !(1..=3650).contains(&days)
    {
        return invalid("interval_days must be between 1 and 3650");
    }
    let next_run: Timestamp = input.next_run_at.parse().map_err(|_| {
        Error::CustomError(
            axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            axa::error::ErrorDetail::new("invalid", "next_run_at must be an RFC 3339 timestamp"),
        )
    })?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let form_def: Option<Value> =
        sqlx::query_scalar("SELECT form FROM catalogue_items WHERE key = $1 AND active")
            .bind(&input.catalogue_key)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(form_def) = form_def else {
        return invalid(format!(
            "no active catalogue item '{}'",
            input.catalogue_key
        ));
    };
    let fields: Vec<Field> = serde_json::from_value(form_def)?;
    let problems = form::validate(&fields, &input.form);
    if !problems.is_empty() {
        return invalid(
            problems
                .iter()
                .map(|(k, p)| format!("{k}: {p}"))
                .collect::<Vec<_>>()
                .join("; "),
        );
    }
    let id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO scheduled_requests \
           (catalogue_key, subject, description, form, requester, interval_days, next_run_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7::timestamptz) RETURNING id",
    )
    .bind(&input.catalogue_key)
    .bind(input.subject.trim())
    .bind(&input.description)
    .bind(Value::Object(input.form))
    .bind(input.requester.trim())
    .bind(input.interval_days)
    .bind(next_run.to_string())
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "schedule.created",
        &id.to_string(),
        json!({"catalogue_key": input.catalogue_key, "interval_days": input.interval_days}),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({"id": id}))
}

async fn remove(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Response> {
    caller.require_admin()?;
    let id = parse_id(&id)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let done = sqlx::query("DELETE FROM scheduled_requests WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if done.rows_affected() == 0 {
        return Err(Error::NotFound);
    }
    audit::record(
        &mut tx,
        &caller.sub,
        "schedule.deleted",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    format::empty_json()
}

async fn run_now(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    caller.require_admin()?;
    let run = run_due(&ctx.db, &caller.tenant, Timestamp::now()).await?;
    format::json(json!({"triggered": run.triggered, "failed": run.failed}))
}

#[derive(sqlx::FromRow)]
struct DueSchedule {
    id: uuid::Uuid,
    catalogue_key: String,
    subject: String,
    description: String,
    form: Value,
    requester: String,
    interval_days: Option<i32>,
    next_run_at: String,
}

/// What one sweep did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    /// Schedules that opened their case.
    pub triggered: usize,
    /// Schedules that could not open one.
    pub failed: usize,
}

/// Why a schedule can never open its case as it stands, or `None` for a fault that may pass.
fn refusal(error: &Error) -> Option<String> {
    match error {
        Error::CustomError(status, detail)
            if *status == axum::http::StatusCode::UNPROCESSABLE_ENTITY =>
        {
            Some(detail.detail.clone().unwrap_or_default())
        }
        Error::NotFound | Error::Sqlx(sqlx::Error::RowNotFound) => {
            Some("something the catalogue item needs is missing".to_owned())
        }
        _ => None,
    }
}

/// Switches a refused schedule off and records why.
async fn pause(tx: &mut db::Tx, id: uuid::Uuid, catalogue_key: &str, reason: &str) -> Result<()> {
    sqlx::query("UPDATE scheduled_requests SET active = false WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    audit::record(
        tx,
        "schedule",
        "schedule.failed",
        &id.to_string(),
        json!({"catalogue_key": catalogue_key, "reason": reason}),
    )
    .await
}

/// Executes all due active schedules for one tenant using `FOR UPDATE SKIP LOCKED`
/// so multi-replica sweeps never double-fire.
///
/// # Errors
///
/// Returns an error if the database fails.
pub async fn run_due(pool: &PgPool, tenant: &str, now: Timestamp) -> Result<Run> {
    let mut tx = db::begin(pool, tenant).await?;
    let rows: Vec<DueSchedule> = sqlx::query_as(
        "SELECT id, catalogue_key, subject, description, form, requester, interval_days, \
           to_char(next_run_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS next_run_at \
         FROM scheduled_requests \
         WHERE active AND next_run_at <= $1::timestamptz \
         ORDER BY next_run_at, id \
         FOR UPDATE SKIP LOCKED",
    )
    .bind(now.to_string())
    .fetch_all(&mut *tx)
    .await?;

    let mut run = Run::default();
    for row in rows {
        let form_map = row.form.as_object().cloned().unwrap_or_default();
        let req = cases::Request {
            catalogue_key: row.catalogue_key.clone(),
            subject: row.subject,
            description: row.description,
            form: form_map,
            language: None,
        };
        let made = cases::create_or_nothing(&mut tx, &row.requester, "schedule", "api", req).await;
        let case_id = match made {
            Ok((id, _)) => id,
            Err(error) => {
                tracing::warn!(%tenant, schedule = %row.id, %error, "schedule opened no case");
                if let Some(reason) = refusal(&error) {
                    pause(&mut tx, row.id, &row.catalogue_key, &reason).await?;
                }
                run.failed += 1;
                continue;
            }
        };
        if let Some(days) = row.interval_days {
            let mut next: Timestamp = row.next_run_at.parse().unwrap_or(now);
            let step = SignedDuration::from_hours(i64::from(days) * 24);
            while next <= now {
                next = next.checked_add(step).map_err(Error::wrap)?;
            }
            sqlx::query(
                "UPDATE scheduled_requests SET next_run_at = $2::timestamptz, last_run_at = $3::timestamptz WHERE id = $1",
            )
            .bind(row.id)
            .bind(next.to_string())
            .bind(now.to_string())
            .execute(&mut *tx)
            .await?;
        } else {
            sqlx::query(
                "UPDATE scheduled_requests SET active = false, last_run_at = $2::timestamptz WHERE id = $1",
            )
            .bind(row.id)
            .bind(now.to_string())
            .execute(&mut *tx)
            .await?;
        }
        audit::record(
            &mut tx,
            "schedule",
            "schedule.triggered",
            &row.id.to_string(),
            json!({"case_id": case_id, "catalogue_key": row.catalogue_key}),
        )
        .await?;
        run.triggered += 1;
    }
    tx.commit().await?;
    Ok(run)
}
