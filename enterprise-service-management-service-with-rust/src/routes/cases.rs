//! Requests, cases, tasks and approvals (spec §6.3 to §6.6).

mod associations;
mod presence;
pub(super) mod retention;

use std::collections::BTreeMap;

use axa::prelude::*;
use axum::http::HeaderMap;
use enterprise_service_management_domain::{
    case::{Priority, Status},
    form::{self, Field},
    rules::{self, RoutingRule},
    sla::{self, Calendar},
    workflow::{self, Step, StepState},
};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::{
    id as parse_id,
    idempotency::{Retry, replay},
    invalid,
};
use crate::{
    audit,
    auth::{Caller, forbidden},
    db, jobs,
};

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/api")
        .add("/requests", post(submit))
        .add("/cases", get(list))
        .add("/cases/{id}", get(show).patch(change))
        .add("/cases/{id}/access", get(inspect_access))
        .add("/cases/{id}/comments", post(comment))
        .add("/cases/{id}/links", post(associations::link))
        .add(
            "/cases/{id}/links/{to}/{relation}",
            delete(associations::unlink),
        )
        .add("/cases/{id}/assets", post(associations::attach_asset))
        .add(
            "/cases/{id}/assets/{asset}",
            delete(associations::detach_asset),
        )
        .add("/cases/{id}/tasks/{key}", post(complete))
        .add("/cases/{id}/satisfaction", post(record_satisfaction))
        .add("/cases/{id}/broadcast", post(broadcast))
        .add("/cases/{id}/pir", post(initiate_pir))
        .add("/cases/{id}/draft-article", post(draft_article))
        .add("/cases/{id}/workaround", put(set_workaround))
        .add("/cases/{id}/hazard", put(assess_hazard))
        .add("/cases/{id}/subcases", post(spawn_subcase))
        .add("/cases/{id}/merge", post(merge_case))
        .add(
            "/cases/{id}/presence",
            get(presence::read).post(presence::heartbeat),
        )
        .add("/cases/{id}/events", get(presence::events))
        .add("/tasks", get(my_tasks))
}

/// What a request is made of, whichever channel it arrives by.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    pub catalogue_key: String,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub form: Map<String, Value>,
    #[serde(default)]
    pub language: Option<String>,
}

/// [`create`] inside a savepoint. A failure leaves no part of a case behind in `tx`, so a caller
/// that goes on, and commits, writes nothing of it.
pub(super) async fn create_or_nothing(
    tx: &mut db::Tx,
    requester: &str,
    actor: &str,
    channel: &'static str,
    request: Request,
) -> Result<(uuid::Uuid, i64)> {
    sqlx::query("SAVEPOINT new_case").execute(&mut **tx).await?;
    let made = create(tx, requester, actor, channel, request).await;
    let end = if made.is_ok() {
        "RELEASE SAVEPOINT new_case"
    } else {
        "ROLLBACK TO SAVEPOINT new_case"
    };
    sqlx::query(end).execute(&mut **tx).await?;
    made
}

/// Creates a case, its tasks, targets and audit entry. Gives the id and number.
///
/// The form is checked for every channel except `email`, which has only free text.
#[allow(clippy::too_many_lines)] // One transaction, read top to bottom.
pub(super) async fn create(
    tx: &mut db::Tx,
    requester: &str,
    actor: &str,
    channel: &'static str,
    request: Request,
) -> Result<(uuid::Uuid, i64)> {
    let item: Option<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(c) || jsonb_build_object('department_key', d.key) FROM catalogue_items c \
         JOIN departments d ON d.id = c.department_id WHERE c.key = $1 AND c.active",
    )
    .bind(&request.catalogue_key)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(item) = item else {
        return invalid(format!("no catalogue item '{}'", request.catalogue_key));
    };
    let fields: Vec<Field> = serde_json::from_value(item["form"].clone())?;
    if channel != "email" {
        let problems = form::validate(&fields, &request.form);
        if !problems.is_empty() {
            return invalid(
                problems
                    .iter()
                    .map(|(k, p)| format!("{k}: {p}"))
                    .collect::<Vec<_>>()
                    .join("; "),
            );
        }
    }
    let routing: Vec<RoutingRule> = serde_json::from_value(item["routing"].clone())?;
    let text = |k: &str| item[k].as_str().unwrap_or_default().to_string();
    let base: Priority = serde_json::from_value(item["priority"].clone())?;
    let (queue, priority) = rules::route(&routing, &request.form, &text("department_key"), base);
    let subject = match request.subject.trim() {
        "" => text("name"),
        s => s.chars().take(200).collect(),
    };

    let number: i64 = sqlx::query_scalar(
        "UPDATE tenants SET next_case_number = next_case_number + 1 WHERE id = current_setting('esm.tenant') \
         RETURNING next_case_number - 1",
    )
    .fetch_one(&mut **tx)
    .await?;
    let language = match request
        .language
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
    {
        Some(l)
            if (2..=5).contains(&l.len())
                && l.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') =>
        {
            l
        }
        Some(_) => return invalid("language must be a lowercase language code"),
        None => sqlx::query_scalar(
            "SELECT preferred_language FROM users WHERE user_name = $1 AND active",
        )
        .bind(requester)
        .fetch_optional(&mut **tx)
        .await?
        .unwrap_or_else(|| "en".to_owned()),
    };
    let primary_lang: String = sqlx::query_scalar(
        "SELECT primary_language FROM tenants WHERE id = current_setting('esm.tenant')",
    )
    .fetch_one(&mut **tx)
    .await?;
    // Active Offer: route secondary-language cases to the least-loaded active qualified agent in the department.
    let auto_assignee: Option<String> = if language == primary_lang {
        None
    } else {
        sqlx::query_scalar(
            "SELECT u.user_name FROM users u \
             WHERE u.active AND u.department = $1 AND $2 = ANY(u.languages) \
             ORDER BY (SELECT count(*) FROM cases c WHERE c.assignee = u.user_name AND c.resolved_at IS NULL), u.user_name \
             LIMIT 1",
        )
        .bind(text("department_key"))
        .bind(&language)
        .fetch_optional(&mut **tx)
        .await?
    };
    let now = Timestamp::now();
    let vec = enterprise_service_management_domain::semantic::embed(&format!(
        "{subject} {}",
        request.description
    ));
    let semantic_vec = (!vec.is_empty()).then_some(vec);
    let case: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO cases (number, catalogue_item_id, department_id, kind, subject, description, form_data, requester, \
           queue, priority, assignee, status, channel, language, semantic_vector, created_at) \
         VALUES ($1, $2::uuid, $3::uuid, $4, $5, $6, $7, $8, $9, $10, $11, 'new', $12, $13, $14, $15::timestamptz) RETURNING id",
    )
    .bind(number)
    .bind(text("id"))
    .bind(text("department_id"))
    .bind(text("kind"))
    .bind(&subject)
    .bind(&request.description)
    .bind(Value::Object(request.form.clone()))
    .bind(requester)
    .bind(&queue)
    .bind(priority.as_str())
    .bind(auto_assignee.as_deref())
    .bind(channel)
    .bind(&language)
    .bind(semantic_vec)
    .bind(now.to_string())
    .fetch_one(&mut **tx)
    .await?;
    set_targets(tx, case, now).await?;
    event(tx, case, Status::New, actor).await?;

    if let Some(key) = item["workflow_key"].as_str() {
        let steps: sqlx::types::Json<Vec<Step>> = sqlx::query_scalar(
            "SELECT steps FROM workflows WHERE key = $1 ORDER BY version DESC LIMIT 1",
        )
        .bind(key)
        .fetch_one(&mut **tx)
        .await?;
        let states = workflow::start(&steps, &request.form);
        for (position, (step, state)) in steps.iter().zip(states).enumerate() {
            let department = super::admin::department_id(tx, &step.department).await?;
            let due_at = step
                .due_hours
                .filter(|_| state == StepState::Ready)
                .map(|h| {
                    now.checked_add(jiff::SignedDuration::from_hours(i64::from(h)))
                        .map(|t| t.to_string())
                })
                .transpose()
                .map_err(Error::wrap)?;
            let ola_due_at = if state == StepState::Ready {
                ola_deadline(tx, department, priority.as_str(), now).await?
            } else {
                None
            };
            sqlx::query(
                "INSERT INTO tasks (case_id, position, key, title, department_id, kind, state, depends_on, due_hours, due_at, ola_due_at, approver, approvers, quorum) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10::timestamptz, $11::timestamptz, $12, $13, $14)",
            )
            .bind(case)
            .bind(i32::try_from(position).unwrap_or(i32::MAX))
            .bind(&step.key)
            .bind(&step.title)
            .bind(department)
            .bind(if step.kind == workflow::StepKind::Approval { "approval" } else { "work" })
            .bind(state.as_str())
            .bind(sqlx::types::Json(&step.depends_on))
            .bind(step.due_hours.and_then(|h| i32::try_from(h).ok()))
            .bind(due_at)
            .bind(ola_due_at)
            .bind(&step.approver)
            .bind(sqlx::types::Json(&step.approvers))
            .bind(i32::try_from(step.quorum.unwrap_or(1)).unwrap_or(1))
            .execute(&mut **tx)
            .await?;
        }
    }
    let detail = json!({"number": number, "catalogue": request.catalogue_key, "channel": channel});
    audit::record(tx, actor, "case.created", &case.to_string(), detail).await?;
    jobs::publish(
        tx,
        "case.created",
        &json!({"case_id": case, "number": number}),
    )
    .await?;
    Ok((case, number))
}

/// Computes an internal OLA deadline for one task department & case priority if configured.
async fn ola_deadline(
    tx: &mut db::Tx,
    department: uuid::Uuid,
    priority: &str,
    from: Timestamp,
) -> Result<Option<String>> {
    let policy: Option<(i32, Option<Value>)> = sqlx::query_as(
        "SELECT target_minutes, calendar FROM ola_policies \
         WHERE department_id = $1 AND priority = $2",
    )
    .bind(department)
    .bind(priority)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((minutes, cal_val)) = policy else {
        return Ok(None);
    };
    let calendar: Option<Calendar> = cal_val.map(serde_json::from_value).transpose()?;
    let mins = u32::try_from(minutes).unwrap_or(0);
    let due = sla::due(from, mins, calendar.as_ref()).map_err(|e| Error::string(&e))?;
    Ok(Some(due.to_string()))
}

/// Sets the response and resolution targets from the department+priority policy, falling back
/// to the tenant's `default_sla_policies` row for that priority when none is configured.
async fn set_targets(tx: &mut db::Tx, case: uuid::Uuid, from: Timestamp) -> Result<()> {
    let dept_policy: Option<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(p) FROM sla_policies p JOIN cases c ON c.department_id = p.department_id \
         AND c.priority = p.priority WHERE c.id = $1",
    )
    .bind(case)
    .fetch_optional(&mut **tx)
    .await?;
    let policy = match dept_policy {
        Some(p) => Some(p),
        None => {
            sqlx::query_scalar(
                "SELECT to_jsonb(p) FROM default_sla_policies p JOIN cases c ON c.priority = p.priority \
                 WHERE c.id = $1",
            )
            .bind(case)
            .fetch_optional(&mut **tx)
            .await?
        }
    };
    let paused: i32 = sqlx::query_scalar("SELECT paused_minutes FROM cases WHERE id = $1")
        .bind(case)
        .fetch_one(&mut **tx)
        .await?;
    let paused = u32::try_from(paused).unwrap_or(0);
    let mut targets = [None, None];
    if let Some(p) = policy {
        let calendar: Option<Calendar> = serde_json::from_value(p["calendar"].clone())?;
        let waits: Vec<sqlx::types::Json<(Timestamp, Timestamp)>> = sqlx::query_scalar(
            "SELECT jsonb_build_array(waited_since, at) FROM case_events \
             WHERE case_id = $1 AND waited_since IS NOT NULL ORDER BY id",
        )
        .bind(case)
        .fetch_all(&mut **tx)
        .await?;
        for (slot, key) in targets
            .iter_mut()
            .zip(["response_minutes", "resolve_minutes"])
        {
            let minutes = p[key]
                .as_u64()
                .and_then(|m| u32::try_from(m).ok())
                .unwrap_or(0);
            let mut due =
                sla::due(from, minutes, calendar.as_ref()).map_err(|e| Error::string(&e))?;
            // The old schema stored only an aggregate in working minutes.
            let mut credit = paused;
            while credit > 0 {
                let step = credit.min(sla::MAX_MINUTES);
                due = sla::due(due, step, calendar.as_ref()).map_err(|e| Error::string(&e))?;
                credit -= step;
            }
            for &sqlx::types::Json((since, until)) in &waits {
                due = sla::postpone(due, since, until, calendar.as_ref())
                    .map_err(|e| Error::string(&e))?;
            }
            *slot = Some(due.to_string());
        }
    }
    let [response, resolve] = targets;
    sqlx::query("UPDATE cases SET response_due = $2::timestamptz, resolve_due = $3::timestamptz WHERE id = $1")
        .bind(case)
        .bind(response)
        .bind(resolve)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn event(tx: &mut db::Tx, case: uuid::Uuid, status: Status, actor: &str) -> Result<()> {
    sqlx::query("INSERT INTO case_events (case_id, status, actor, at, waited_since) \
        SELECT id, $2, $3, CASE WHEN waiting_since IS NULL THEN clock_timestamp() ELSE now() END, waiting_since FROM cases WHERE id = $1")
        .bind(case)
        .bind(status.as_str())
        .bind(actor)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(super) async fn set_status(
    tx: &mut db::Tx,
    case: uuid::Uuid,
    status: Status,
    actor: &str,
) -> Result<()> {
    sqlx::query(
        "UPDATE cases SET status = $2, resolved_at = CASE \
           WHEN $2 IN ('resolved', 'rejected', 'cancelled') THEN now() WHEN $2 = 'closed' THEN resolved_at ELSE NULL END \
         WHERE id = $1",
    )
    .bind(case)
    .bind(status.as_str())
    .execute(&mut **tx)
    .await?;
    // Record the interval before clearing waiting_since.
    event(tx, case, status, actor).await?;
    if status == Status::Waiting {
        sqlx::query(
            "UPDATE cases SET waiting_since = coalesce(waiting_since, now()) WHERE id = $1",
        )
        .bind(case)
        .execute(&mut **tx)
        .await?;
    } else {
        resume(tx, case).await?;
    }
    super::federation::queue_status(tx, case, status.as_str()).await?;
    jobs::publish(
        tx,
        "case.status_changed",
        &json!({"case_id": case, "status": status.as_str()}),
    )
    .await
}

/// Ends a wait, if there was one: each target still ahead when it began moves on by the working time
/// spent waiting.
async fn resume(tx: &mut db::Tx, case: uuid::Uuid) -> Result<()> {
    let waiting: Option<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('since', c.waiting_since, 'now', now(), 'calendar', coalesce(p.calendar, dp.calendar), \
           'response', CASE WHEN c.first_response_at IS NULL AND c.response_due > c.waiting_since THEN c.response_due END, \
           'resolve', CASE WHEN c.resolve_due > c.waiting_since THEN c.resolve_due END) \
         FROM cases c \
         LEFT JOIN sla_policies p ON p.department_id = c.department_id AND p.priority = c.priority \
         LEFT JOIN default_sla_policies dp ON dp.priority = c.priority \
         WHERE c.id = $1 AND c.waiting_since IS NOT NULL",
    )
    .bind(case)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(waiting) = waiting else {
        return Ok(());
    };
    resume_tasks(tx, case, None).await?;
    let calendar: Option<Calendar> = serde_json::from_value(waiting["calendar"].clone())?;
    let since: Timestamp = serde_json::from_value(waiting["since"].clone())?;
    let now: Timestamp = serde_json::from_value(waiting["now"].clone())?;
    let mut moved = [None, None];
    for (slot, key) in moved.iter_mut().zip(["response", "resolve"]) {
        let due: Option<Timestamp> = serde_json::from_value(waiting[key].clone())?;
        if let Some(due) = due {
            let due =
                sla::postpone(due, since, now, calendar.as_ref()).map_err(|e| Error::string(&e))?;
            *slot = Some(due.to_string());
        }
    }
    let [response, resolve] = moved;
    sqlx::query(
        "UPDATE cases SET response_due = coalesce($2::timestamptz, response_due), \
           resolve_due = coalesce($3::timestamptz, resolve_due), \
           paused_seconds = paused_seconds + extract(epoch FROM now() - waiting_since)::bigint, \
           waiting_since = NULL WHERE id = $1",
    )
    .bind(case)
    .bind(response)
    .bind(resolve)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Skips every step still waiting or ready, when nothing more will be done on a case.
async fn skip_open_tasks(tx: &mut db::Tx, case: uuid::Uuid) -> Result<()> {
    sqlx::query(
        "UPDATE tasks SET state = 'skipped' WHERE case_id = $1 AND state IN ('pending', 'ready')",
    )
    .bind(case)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// End the pause for a task being completed or all remaining ready tasks on resume.
/// Subtracting the allowance recovers the time the task became ready.
async fn resume_tasks(tx: &mut db::Tx, case: uuid::Uuid, key: Option<&str>) -> Result<()> {
    sqlx::query(
        "UPDATE tasks t SET due_at = t.due_at + (now() - greatest(c.waiting_since, \
             t.due_at - make_interval(hours => t.due_hours))) \
         FROM cases c WHERE c.id = $1 AND t.case_id = c.id AND t.state = 'ready' \
           AND t.due_at > c.waiting_since AND ($2::text IS NULL OR t.key = $2)",
    )
    .bind(case)
    .bind(key)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// What a caller may see of a case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Access {
    /// Everything; the caller raised it.
    Requester,
    /// Everything, and may work it.
    Agent,
    /// Everything, read only: an administrator, and the department is not restricted.
    Observer,
    /// The heading and the caller's department's tasks only.
    Tasks,
}

/// The case and the caller's access, or `404`: an unseen case does not exist. `lock` holds the row.
pub(super) async fn load(
    tx: &mut db::Tx,
    caller: &Caller,
    case: uuid::Uuid,
    lock: bool,
) -> Result<(Value, Access)> {
    if lock {
        sqlx::query("SELECT 1 FROM cases WHERE id = $1 FOR UPDATE")
            .bind(case)
            .execute(&mut **tx)
            .await?;
    }
    let found: Option<Value> = sqlx::query_scalar(
        "SELECT (to_jsonb(c) - 'tenant') || jsonb_build_object('department', d.key, 'restricted', d.restricted, \
           'catalogue_name', i.name, 'task_departments', coalesce((SELECT jsonb_agg(DISTINCT td.key) FROM tasks t \
           JOIN departments td ON td.id = t.department_id WHERE t.case_id = c.id), '[]')) \
         FROM cases c JOIN departments d ON d.id = c.department_id JOIN catalogue_items i ON i.id = c.catalogue_item_id \
         WHERE c.id = $1",
    )
    .bind(case)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(found) = found else {
        return Err(Error::NotFound);
    };
    let access = if found["department"]
        .as_str()
        .is_some_and(|d| caller.works_in(d))
    {
        Access::Agent
    } else if found["requester"].as_str() == Some(&caller.sub) {
        Access::Requester
    } else if caller.admin && found["restricted"] == false {
        Access::Observer
    } else if found["task_departments"].as_array().is_some_and(|a| {
        a.iter()
            .filter_map(Value::as_str)
            .any(|d| caller.works_in(d))
    }) {
        Access::Tasks
    } else {
        return Err(Error::NotFound);
    };
    Ok((found, access))
}

async fn submit(
    State(ctx): State<AppContext>,
    caller: Caller,
    headers: HeaderMap,
    Json(request): Json<Request>,
) -> Result<Response> {
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let retry = Retry::check(&mut tx, &caller, &headers, ("portal", &request)).await?;
    intake(tx, &caller, &caller.sub, "portal", request, retry).await
}

/// Portal and parsed mail share a receipt format. A replay goes through the
/// original requester’s access check even when the actor is a gateway.
pub(super) async fn intake(
    mut tx: db::Tx,
    actor: &Caller,
    requester: &str,
    channel: &'static str,
    request: Request,
    retry: Retry,
) -> Result<Response> {
    if let Retry::Replay(case) = retry {
        let reader = Caller {
            sub: requester.to_owned(),
            tenant: actor.tenant.clone(),
            departments: std::collections::BTreeSet::new(),
            admin: false,
            service: false,
        };
        let (found, _) = load(&mut tx, &reader, case, false).await?;
        return Ok(replay(format::json(
            json!({"id":case,"number":found["number"]}),
        )?));
    }
    let (case, number) = create(&mut tx, requester, &actor.sub, channel, request).await?;
    retry.save(&mut tx, case).await?;
    tx.commit().await?;
    format::json(json!({"id":case,"number":number}))
}

#[derive(Deserialize)]
struct Filter {
    status: Option<String>,
    queue: Option<String>,
    kind: Option<String>,
    #[serde(default)]
    mine: bool,
    #[serde(default)]
    assigned: bool,
    limit: Option<u32>,
    #[serde(default)]
    offset: u32,
}

/// Headings only, most urgent first. A restricted case seen only through a task shows its catalogue
/// name in place of its subject.
async fn list(
    State(ctx): State<AppContext>,
    caller: Caller,
    Query(filter): Query<Filter>,
) -> Result<Response> {
    let (limit, offset) = super::Page {
        limit: filter.limit,
        offset: filter.offset,
    }
    .bounds(200)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id', c.id, 'number', c.number, 'kind', c.kind, 'status', c.status, \
           'priority', c.priority, 'queue', c.queue, 'department', d.key, 'assignee', c.assignee, \
           'major_incident', c.major_incident, \
           'created_at', c.created_at, 'response_due', c.response_due, 'resolve_due', c.resolve_due, \
           'subject', CASE WHEN d.restricted AND c.requester <> $1 AND NOT $2::jsonb ? d.key THEN i.name ELSE c.subject END) \
         FROM cases c JOIN departments d ON d.id = c.department_id JOIN catalogue_items i ON i.id = c.catalogue_item_id \
         WHERE (c.requester = $1 OR $2::jsonb ? d.key OR ($3 AND NOT d.restricted) OR EXISTS (SELECT 1 FROM tasks t \
             JOIN departments td ON td.id = t.department_id WHERE t.case_id = c.id AND $2::jsonb ? td.key)) \
           AND ($4::text IS NULL OR c.status = $4) AND ($5::text IS NULL OR c.queue = $5) \
           AND ($6::text IS NULL OR c.kind = $6) AND (NOT $7 OR c.requester = $1) \
           AND (NOT $10 OR c.assignee = $1) \
         ORDER BY array_position(ARRAY['urgent','high','normal','low'], c.priority), c.resolve_due NULLS LAST, c.number \
         LIMIT $8 OFFSET $9",
    )
    .bind(&caller.sub)
    .bind(caller.departments_json())
    .bind(caller.admin)
    .bind(filter.status)
    .bind(filter.queue)
    .bind(filter.kind)
    .bind(filter.mine)
    .bind(limit)
    .bind(offset)
    .bind(filter.assigned)
    .fetch_all(&mut *tx)
    .await?;
    format::json(rows)
}

/// Expose only the number through the inbox. A task-only viewer gets no other case data.
pub(super) async fn notification_number(
    tx: &mut db::Tx,
    caller: &Caller,
    case: uuid::Uuid,
) -> Result<i64> {
    let (found, access) = load(tx, caller, case, false).await?;
    if found["restricted"] == true && access != Access::Requester {
        audit::record(
            tx,
            &caller.sub,
            "case.read",
            &case.to_string(),
            json!({"via":"notification","tasks_only":access == Access::Tasks}),
        )
        .await?;
    }
    found["number"].as_i64().ok_or(Error::NotFound)
}

/// Filters case links to only those pointing to cases visible to `caller`, and collects
/// Known Error Database (KEDB) workarounds from visible linked `problem` cases.
async fn visible_links_and_kedb(
    tx: &mut db::Tx,
    caller: &Caller,
    text: &str,
    access: Access,
) -> Result<(Vec<Value>, Vec<Value>)> {
    let links = db::rows(
        tx,
        "SELECT (to_jsonb(l) - 'tenant') || jsonb_build_object('from_number', f.number, 'to_number', t.number) \
         FROM case_links l JOIN cases f ON f.id = l.from_case JOIN cases t ON t.id = l.to_case \
         WHERE l.from_case = $1::uuid OR l.to_case = $1::uuid ORDER BY f.number, t.number, l.relation",
        &[text],
    )
    .await?;
    let mut visible = Vec::with_capacity(links.len());
    let mut known_errors = Vec::new();
    let mut seen_kedb = std::collections::BTreeSet::new();
    for mut link in links {
        let other = ["from_case", "to_case"]
            .iter()
            .filter_map(|k| link[*k].as_str())
            .find(|id| *id != text);
        let Some(other) = other.map(ToOwned::to_owned) else {
            continue;
        };
        let (other_case, other_access) = match load(tx, caller, parse_id(&other)?, false).await {
            Ok(pair) => pair,
            Err(Error::NotFound) => continue,
            Err(error) => return Err(error),
        };
        link["can_unlink"] = (caller.admin
            && link["from_case"] == text
            && associations::may_link(access, other_access))
        .into();
        if other_access != Access::Tasks
            && other_case["kind"] == "problem"
            && other_case["known_error"] == true
            && let Some(wa) = other_case["workaround"].as_str().filter(|s| !s.is_empty())
            && seen_kedb.insert(other)
        {
            known_errors.push(json!({
                "case_id": other_case["id"],
                "case_number": other_case["number"],
                "subject": other_case["subject"],
                "workaround": wa,
            }));
        }
        visible.push(link);
    }
    Ok((visible, known_errors))
}

async fn show(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
) -> Result<Response> {
    let case = parse_id(&case)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (mut found, access) = load(&mut tx, &caller, case, false).await?;
    let text = case.to_string();
    let mut tasks = db::rows(
        &mut tx,
        "SELECT (to_jsonb(t) - 'tenant') || jsonb_build_object('department', d.key, \
           'approvals_count', (SELECT count(*) FROM task_votes v WHERE v.task_id = t.id AND v.decision = 'approve'), \
           'voters', coalesce((SELECT jsonb_agg(v.voter ORDER BY v.created_at) FROM task_votes v WHERE v.task_id = t.id AND v.decision = 'approve'), '[]'::jsonb), \
           'can_decide', t.kind = 'approval' AND t.state = 'ready' AND c.requester <> $2 \
             AND $3::jsonb ? d.key \
             AND NOT EXISTS (SELECT 1 FROM task_votes v WHERE v.task_id = t.id AND v.voter = $2) \
             AND CASE WHEN jsonb_array_length(t.approvers) > 0 \
                 THEN EXISTS (SELECT 1 FROM jsonb_array_elements_text(t.approvers) a(who) WHERE approval_allowed(t.department_id, a.who, $2)) \
                 ELSE approval_allowed(t.department_id, t.approver, $2) END, \
           'paused', t.state = 'ready' AND (t.due_at > c.waiting_since) IS TRUE) FROM tasks t \
         JOIN departments d ON d.id = t.department_id JOIN cases c ON c.id = t.case_id \
         WHERE t.case_id = $1::uuid ORDER BY t.position",
        &[&text, &caller.sub, &caller.departments_json()],
    )
    .await?;
    let restricted = found["restricted"] == true;
    if access == Access::Tasks && restricted {
        tasks.retain(|t| t["department"].as_str().is_some_and(|d| caller.works_in(d)));
        found = json!({"id": found["id"], "number": found["number"], "status": found["status"],
                "priority": found["priority"], "department": found["department"], "restricted": true,
                "subject": found["catalogue_name"]});
    }
    let hidden = access == Access::Tasks && restricted;
    let mut comments = Vec::new();
    let mut links = Vec::new();
    let mut assets = Vec::new();
    let mut linked_known_errors = Vec::new();
    if !hidden {
        comments = db::rows(&mut tx, "SELECT to_jsonb(c) - 'tenant' FROM comments c WHERE case_id = $1::uuid ORDER BY created_at", &[&text]).await?;
        if access == Access::Requester {
            comments.retain(|c| c["internal"] == false);
        }
        (links, linked_known_errors) =
            visible_links_and_kedb(&mut tx, &caller, &text, access).await?;
        assets = db::rows(&mut tx, "SELECT to_jsonb(a) - 'tenant' FROM assets a JOIN case_assets ca ON ca.asset_id = a.id WHERE ca.case_id = $1::uuid ORDER BY a.tag", &[&text]).await?;
    }
    // Data access to a restricted case is itself recorded (spec §12).
    if restricted && access != Access::Requester {
        audit::record(
            &mut tx,
            &caller.sub,
            "case.read",
            &text,
            json!({"tasks_only": hidden}),
        )
        .await?;
    }
    if !(caller.admin && access == Access::Agent)
        && let Some(fields) = found.as_object_mut()
    {
        fields.remove("legal_hold");
    }
    if access == Access::Agent && found["channel"] == "email" {
        let threaded: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM case_mail WHERE case_id = $1 AND outbound_comment IS NULL)",
        ).bind(case).fetch_one(&mut *tx).await?;
        found["can_email"] = threaded.into();
    }
    if access == Access::Requester {
        let rated: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM case_satisfaction WHERE case_id = $1)",
        )
        .bind(case)
        .fetch_one(&mut *tx)
        .await?;
        found["satisfaction_rated"] = rated.into();
    }
    tx.commit().await?;
    found["tasks"] = tasks.into();
    found["comments"] = comments.into();
    found["links"] = links.into();
    found["assets"] = assets.into();
    if !linked_known_errors.is_empty() {
        found["linked_known_errors"] = linked_known_errors.into();
    }
    found["can_work"] = (access == Access::Agent).into();
    format::json(found)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SatisfactionInput {
    rating: i16,
}

/// Records one 1–5 requester satisfaction rating on a resolved or closed case (§6.13).
/// Individual scores are never written to the audit log or exposed to agents.
async fn record_satisfaction(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
    Json(input): Json<SatisfactionInput>,
) -> Result<Response> {
    let case = parse_id(&case)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (found, access) = load(&mut tx, &caller, case, true).await?;
    if access != Access::Requester {
        return forbidden("only the requester may rate this case");
    }
    if !matches!(found["status"].as_str(), Some("resolved" | "closed")) {
        return invalid("only a resolved or closed case can be rated");
    }
    if !(1..=5).contains(&input.rating) {
        return invalid("rating must be from 1 to 5");
    }
    let inserted = sqlx::query(
        "INSERT INTO case_satisfaction (case_id, rating) VALUES ($1, $2) ON CONFLICT (case_id) DO NOTHING",
    )
    .bind(case)
    .bind(input.rating)
    .execute(&mut *tx)
    .await?;
    if inserted.rows_affected() == 0 {
        return invalid("satisfaction already recorded for this case");
    }
    audit::record(
        &mut tx,
        &caller.sub,
        "case.satisfaction_recorded",
        &case.to_string(),
        json!({}),
    )
    .await?;
    // Low-CSAT recovery hook: publishes an ids-only webhook event (never the numeric score).
    if input.rating <= 2 {
        jobs::publish(
            &mut tx,
            "case.satisfaction.low",
            &json!({"case_id": case, "number": found["number"]}),
        )
        .await?;
    }
    tx.commit().await?;
    format::empty_json()
}

/// Explains the visibility rules in effect for a case (§6.11, §7.2).
async fn inspect_access(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
) -> Result<Response> {
    let case = parse_id(&case)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (found, access) = load(&mut tx, &caller, case, false).await?;
    if !matches!(access, Access::Agent | Access::Observer) {
        return forbidden("only the owning department or an administrator may inspect case access");
    }
    let restricted = found["restricted"] == true;
    let department = found["department"].as_str().unwrap_or_default().to_owned();
    let requester = found["requester"].as_str().unwrap_or_default().to_owned();
    let task_scope = if restricted {
        "tasks_only"
    } else {
        "read_only"
    };
    let task_departments: Vec<Value> = sqlx::query_scalar(
        "SELECT DISTINCT td.key FROM tasks t JOIN departments td ON td.id = t.department_id \
         WHERE t.case_id = $1 AND td.key <> $2 ORDER BY td.key",
    )
    .bind(case)
    .bind(&department)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|dept: String| json!({"department": dept, "scope": task_scope}))
    .collect();
    let active_approval_cover: Vec<Value> = sqlx::query_scalar(
        "SELECT DISTINCT jsonb_build_object('department', td.key, 'approver', t.approver, \
           'deputy', a.deputy, 'ends_at', a.ends_at) \
         FROM tasks t JOIN departments td ON td.id = t.department_id \
         JOIN approval_cover a ON a.department_id = t.department_id AND a.delegator = t.approver \
         WHERE t.case_id = $1 AND t.kind = 'approval' AND t.approver IS NOT NULL \
           AND a.starts_at <= statement_timestamp() AND statement_timestamp() < a.ends_at \
         ORDER BY 1",
    )
    .bind(case)
    .fetch_all(&mut *tx)
    .await?;
    if restricted {
        audit::record(
            &mut tx,
            &caller.sub,
            "case.read",
            &case.to_string(),
            json!({"via": "access_inspector"}),
        )
        .await?;
    }
    tx.commit().await?;
    format::json(json!({
        "department": department,
        "restricted": restricted,
        "requester": requester,
        "administrators_see": !restricted,
        "task_departments": task_departments,
        "active_approval_cover": active_approval_cover,
    }))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Change {
    status: Option<Status>,
    assignee: Option<String>,
    priority: Option<Priority>,
    #[serde(default)]
    resolution_note: Option<String>,
    #[serde(default)]
    major_incident: Option<bool>,
}

/// A case with a critical hazard (likelihood x severity of 16 or more) is resolved only by someone
/// who says in a resolution note what was done.
fn needs_resolution_note(found: &Value) -> bool {
    let score = |key: &str| found[key].as_i64().unwrap_or(0);
    score("hazard_likelihood") * score("hazard_severity") >= 16
}

/// Refuses a change that could not be right whoever asked for it.
fn acceptable(change: &Change, current: Status) -> Result<()> {
    // A finished case keeps the targets it was measured against, also when this change finishes it.
    if change.priority.is_some()
        && matches!(
            change.status.unwrap_or(current),
            Status::Resolved | Status::Closed | Status::Rejected | Status::Cancelled
        )
    {
        return invalid("a finished case keeps its priority");
    }
    if change
        .assignee
        .as_ref()
        .is_some_and(|a| a.chars().count() > 200)
    {
        return invalid("an assignee is at most 200 characters");
    }
    if let Some(note) = &change.resolution_note {
        if change.status != Some(Status::Resolved) {
            return invalid("a resolution note requires status resolved");
        }
        if note.trim().is_empty() || note.chars().count() > 10_000 {
            return invalid("resolution_note is required and at most 10000 characters");
        }
    }
    Ok(())
}

/// Check the caller's current role on every attempt. A successful transition
/// has already moved the case out of its original status on a replay.
fn require_change_access(
    access: Access,
    change: &Change,
    current: Status,
    repeated: bool,
) -> Result<()> {
    let own = access == Access::Requester
        && change.assignee.is_none()
        && change.priority.is_none()
        && change.resolution_note.is_none()
        && change.major_incident.is_none()
        && match change.status {
            Some(Status::Cancelled) => true,
            Some(Status::InProgress | Status::Closed) => repeated || current == Status::Resolved,
            _ => false,
        };
    if access == Access::Agent || own {
        Ok(())
    } else {
        forbidden("only the owning department may change this case")
    }
}

async fn change(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
    headers: HeaderMap,
    Json(mut change): Json<Change>,
) -> Result<Response> {
    let case = parse_id(&case)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (found, access) = load(&mut tx, &caller, case, true).await?;
    let current: Status = serde_json::from_value(found["status"].clone())?;
    let agent = access == Access::Agent;
    let retry = Retry::check(&mut tx, &caller, &headers, ("change", case, &change)).await?;
    let repeated = matches!(retry, Retry::Replay(_));
    require_change_access(access, &change, current, repeated)?;
    if repeated {
        return Ok(replay(format::empty_json()?));
    }
    acceptable(&change, current)?;
    // Ignore repeated values only after checking permissions for every requested field.
    change.status = change.status.filter(|s| *s != current);
    change.priority = change.priority.filter(|p| found["priority"] != p.as_str());
    change.assignee = change
        .assignee
        .map(|a| a.trim().to_owned())
        .filter(|a| a != found["assignee"].as_str().unwrap_or_default());
    change.major_incident = change
        .major_incident
        .filter(|m| found["major_incident"].as_bool() != Some(*m));
    if change.major_incident == Some(true) && found["kind"] != "incident" {
        return invalid("only incidents can be marked as major incidents");
    }
    if change.status.is_none()
        && change.assignee.is_none()
        && change.priority.is_none()
        && change.major_incident.is_none()
    {
        return invalid("nothing to change");
    }
    if let Some(next) = change.status {
        if !current.may_become(next) {
            return invalid(format!(
                "a {} case cannot become {}",
                current.as_str(),
                next.as_str()
            ));
        }
        let open: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM tasks WHERE case_id = $1 AND state IN ('pending', 'ready')",
        )
        .bind(case)
        .fetch_one(&mut *tx)
        .await?;
        if next == Status::Resolved && open > 0 {
            return invalid("the case has open tasks");
        }
        if next == Status::Resolved
            && change.resolution_note.is_none()
            && needs_resolution_note(&found)
        {
            return invalid("critical safety hazard requires a resolution note");
        }
        if next == Status::Cancelled {
            skip_open_tasks(&mut tx, case).await?;
        }
        set_status(&mut tx, case, next, &caller.sub).await?;
        audit::record(
            &mut tx,
            &caller.sub,
            "case.status_changed",
            &case.to_string(),
            json!({"from": current.as_str(), "to": next.as_str()}),
        )
        .await?;
        if next == Status::Resolved
            && let Some(note) = change.resolution_note.as_deref()
        {
            record_resolution_note(&mut tx, case, &caller.sub, note).await?;
        }
    }
    apply_case_fields(&mut tx, case, &found, &change, &caller.sub).await?;
    if agent {
        responded(&mut tx, case).await?;
    }
    retry.save(&mut tx, case).await?;
    tx.commit().await?;
    format::empty_json()
}

/// Changes the priority or assignee for a caller that is not `PATCH` itself (an approved AI
/// action), under the same rules, targets and audit entries. `actor` works in the owning department.
pub(super) async fn change_fields(
    tx: &mut db::Tx,
    case: uuid::Uuid,
    found: &Value,
    priority: Option<Priority>,
    assignee: Option<String>,
    actor: &str,
) -> Result<()> {
    let mut change = Change {
        status: None,
        assignee,
        priority,
        resolution_note: None,
        major_incident: None,
    };
    acceptable(&change, serde_json::from_value(found["status"].clone())?)?;
    change.priority = change.priority.filter(|p| found["priority"] != p.as_str());
    change.assignee = change
        .assignee
        .filter(|a| a != found["assignee"].as_str().unwrap_or_default());
    if change.priority.is_none() && change.assignee.is_none() {
        return Ok(());
    }
    apply_case_fields(tx, case, found, &change, actor).await?;
    responded(tx, case).await
}

async fn apply_case_fields(
    tx: &mut db::Tx,
    case: uuid::Uuid,
    found: &Value,
    change: &Change,
    actor: &str,
) -> Result<()> {
    if let Some(assignee) = &change.assignee {
        sqlx::query("UPDATE cases SET assignee = nullif($2, '') WHERE id = $1")
            .bind(case)
            .bind(assignee)
            .execute(&mut **tx)
            .await?;
        audit::record(
            tx,
            actor,
            "case.assigned",
            &case.to_string(),
            json!({"assignee": assignee}),
        )
        .await?;
    }
    if let Some(priority) = change.priority {
        sqlx::query("UPDATE cases SET priority = $2 WHERE id = $1")
            .bind(case)
            .bind(priority.as_str())
            .execute(&mut **tx)
            .await?;
        let created: Timestamp = serde_json::from_value(found["created_at"].clone())?;
        set_targets(tx, case, created).await?;
        audit::record(
            tx,
            actor,
            "case.priority_changed",
            &case.to_string(),
            json!({"priority": priority.as_str()}),
        )
        .await?;
    }
    if let Some(major) = change.major_incident {
        set_major_incident(tx, case, major, actor).await?;
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HazardInput {
    likelihood: i16,
    severity: i16,
    #[serde(default)]
    summary: Option<String>,
}

fn hazard_band(score: i16) -> &'static str {
    match score {
        1..=4 => "low",
        5..=9 => "moderate",
        10..=15 => "high",
        _ => "critical",
    }
}

/// Record or update an operational safety & hazard assessment (likelihood x severity)
/// on a change or incident case.
/// Spawn an independent child case linked to `parent` via `caused_by`.
/// The child has its own owning department, workflow, lifecycle and SLA targets.
async fn spawn_subcase(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(parent): Path<String>,
    Json(request): Json<Request>,
) -> Result<Response> {
    let parent = parse_id(&parent)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (_, access) = load(&mut tx, &caller, parent, true).await?;
    if access != Access::Agent {
        return forbidden("only the owning department may spawn a sub-case");
    }
    let key = request.catalogue_key.clone();
    let (child_id, number) = create(&mut tx, &caller.sub, &caller.sub, "api", request).await?;
    sqlx::query(
        "INSERT INTO case_links (from_case, to_case, relation) VALUES ($1, $2, 'caused_by') \
         ON CONFLICT DO NOTHING",
    )
    .bind(child_id)
    .bind(parent)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "case.subcase_spawned",
        &parent.to_string(),
        json!({"child_id": child_id, "catalogue_key": key}),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({"id": child_id, "number": number}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MergeInput {
    target_case_id: uuid::Uuid,
    #[serde(default)]
    note: Option<String>,
}

/// Atomically merges a duplicate case into `target_case_id` in the same owning department:
/// links `duplicate_of`, records cross-reference comments, closes the source case, and audits
/// `case.merged`. Refuses self-merge, cross-department merge, and unseen/restricted cases.
async fn merge_case(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(source): Path<String>,
    Json(input): Json<MergeInput>,
) -> Result<Response> {
    let source_id = parse_id(&source)?;
    let target_id = input.target_case_id;
    if source_id == target_id {
        return invalid("cannot merge a case into itself");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    // Lock in deterministic UUID order to prevent deadlocks under concurrent merges.
    let (src_row, src_access, tgt_row, tgt_access) = if source_id < target_id {
        let (sr, sa) = load(&mut tx, &caller, source_id, true).await?;
        let (tr, ta) = load(&mut tx, &caller, target_id, true).await?;
        (sr, sa, tr, ta)
    } else {
        let (tr, ta) = load(&mut tx, &caller, target_id, true).await?;
        let (sr, sa) = load(&mut tx, &caller, source_id, true).await?;
        (sr, sa, tr, ta)
    };
    if src_access != Access::Agent || tgt_access != Access::Agent {
        return forbidden("only owning-department staff may merge cases");
    }
    if src_row["department"] != tgt_row["department"] {
        return invalid("cases can only be merged within the same owning department");
    }
    let src_status = src_row["status"].as_str().unwrap_or("");
    let tgt_status = tgt_row["status"].as_str().unwrap_or("");
    if matches!(src_status, "closed" | "cancelled" | "rejected") {
        return invalid("source case is already finished");
    }
    if matches!(tgt_status, "closed" | "cancelled" | "rejected") {
        return invalid("target case is already finished");
    }
    let src_num = src_row["number"].as_i64().unwrap_or(0);
    let tgt_num = tgt_row["number"].as_i64().unwrap_or(0);
    let suffix = input
        .note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(String::new, |n| format!(" {n}"));

    sqlx::query(
        "INSERT INTO case_links (from_case, to_case, relation) VALUES ($1, $2, 'duplicate_of') \
         ON CONFLICT DO NOTHING",
    )
    .bind(source_id)
    .bind(target_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO comments (case_id, author, body, internal) VALUES ($1, $2, $3, false)",
    )
    .bind(source_id)
    .bind(&caller.sub)
    .bind(format!("Merged into Case #{tgt_num}.{suffix}"))
    .execute(&mut *tx)
    .await?;

    sqlx::query("INSERT INTO comments (case_id, author, body, internal) VALUES ($1, $2, $3, true)")
        .bind(target_id)
        .bind(&caller.sub)
        .bind(format!(
            "Merged duplicate Case #{src_num} into this case.{suffix}"
        ))
        .execute(&mut *tx)
        .await?;

    // The work carries on in the target: nothing is left to do, or to decide, on the duplicate.
    skip_open_tasks(&mut tx, source_id).await?;
    set_status(&mut tx, source_id, Status::Closed, &caller.sub).await?;
    sqlx::query("UPDATE cases SET resolved_at = coalesce(resolved_at, now()) WHERE id = $1")
        .bind(source_id)
        .execute(&mut *tx)
        .await?;

    audit::record(
        &mut tx,
        &caller.sub,
        "case.merged",
        &source_id.to_string(),
        json!({
            "target_case_id": target_id,
            "source_number": src_num,
            "target_number": tgt_num,
        }),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({
        "merged_case_id": source_id,
        "target_case_id": target_id,
        "target_number": tgt_num,
        "status": "closed",
    }))
}

async fn assess_hazard(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
    Json(input): Json<HazardInput>,
) -> Result<Response> {
    let case = parse_id(&case)?;
    if !(1..=5).contains(&input.likelihood) || !(1..=5).contains(&input.severity) {
        return invalid("likelihood and severity must each be between 1 and 5");
    }
    let summary = input
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if summary.is_some_and(|s| s.chars().count() > 2000) {
        return invalid("summary is at most 2000 characters");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (found, access) = load(&mut tx, &caller, case, true).await?;
    if access != Access::Agent {
        return forbidden("only the owning department may record a safety hazard assessment");
    }
    if !matches!(found["kind"].as_str(), Some("change" | "incident")) {
        return invalid("safety hazard assessment applies to change and incident cases");
    }
    let score = input.likelihood * input.severity;
    let band = hazard_band(score);
    sqlx::query(
        "UPDATE cases SET hazard_likelihood = $2, hazard_severity = $3, hazard_summary = $4 \
         WHERE id = $1",
    )
    .bind(case)
    .bind(input.likelihood)
    .bind(input.severity)
    .bind(summary)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "case.hazard_assessed",
        &case.to_string(),
        json!({
            "likelihood": input.likelihood,
            "severity": input.severity,
            "score": score,
            "band": band,
        }),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({
        "likelihood": input.likelihood,
        "severity": input.severity,
        "score": score,
        "band": band,
    }))
}

async fn set_major_incident(
    tx: &mut db::Tx,
    case: uuid::Uuid,
    major: bool,
    actor: &str,
) -> Result<()> {
    sqlx::query("UPDATE cases SET major_incident = $2 WHERE id = $1")
        .bind(case)
        .bind(major)
        .execute(&mut **tx)
        .await?;
    audit::record(
        tx,
        actor,
        "case.major_incident_changed",
        &case.to_string(),
        json!({"major_incident": major}),
    )
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BroadcastInput {
    body: String,
    #[serde(default)]
    resolve_children: bool,
}

#[derive(sqlx::FromRow)]
struct LinkedChild {
    id: uuid::Uuid,
    status: String,
    open_tasks: i64,
    critical: bool,
}

/// Broadcast a public update from a major incident to linked non-terminal child cases
/// owned by the caller's departments, optionally resolving eligible children.
async fn broadcast(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
    Json(input): Json<BroadcastInput>,
) -> Result<Response> {
    let case = parse_id(&case)?;
    let text = input.body.trim();
    if text.is_empty() || text.chars().count() > 10_000 {
        return invalid("body is required and at most 10000 characters");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (found, access) = load(&mut tx, &caller, case, true).await?;
    if access != Access::Agent {
        return forbidden("only the owning department may broadcast on a major incident");
    }
    if found["major_incident"] != true && found["kind"] != "problem" {
        return invalid("only major incidents or problem records can broadcast updates");
    }
    let cid = add_comment(&mut tx, case, &caller.sub, text, false).await?;
    responded(&mut tx, case).await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "case.commented",
        &case.to_string(),
        json!({"comment_id": cid, "internal": false}),
    )
    .await?;

    let children: Vec<LinkedChild> = sqlx::query_as(
        "SELECT DISTINCT c.id, c.status, \
           coalesce(c.hazard_likelihood * c.hazard_severity >= 16, false) AS critical, \
           (SELECT count(*) FROM tasks t WHERE t.case_id = c.id AND t.state IN ('pending', 'ready')) AS open_tasks \
         FROM case_links l \
         JOIN cases c ON c.id = CASE WHEN l.from_case = $1 THEN l.to_case ELSE l.from_case END \
         JOIN departments d ON d.id = c.department_id \
         WHERE (l.from_case = $1 OR l.to_case = $1) \
           AND l.relation IN ('caused_by', 'duplicate_of', 'relates_to') \
           AND c.status NOT IN ('closed', 'rejected', 'cancelled') \
           AND $2::jsonb ? d.key",
    )
    .bind(case)
    .bind(caller.departments_json())
    .fetch_all(&mut *tx)
    .await?;

    let mut children_updated = 0_u64;
    let mut children_resolved = 0_u64;
    for child in children {
        let child_cid = add_comment(&mut tx, child.id, &caller.sub, text, false).await?;
        responded(&mut tx, child.id).await?;
        audit::record(
            &mut tx,
            &caller.sub,
            "case.commented",
            &child.id.to_string(),
            json!({"comment_id": child_cid, "internal": false, "broadcast_from": case}),
        )
        .await?;
        children_updated += 1;
        if input.resolve_children && child.open_tasks == 0 && !child.critical {
            let current: Status = serde_json::from_value(Value::String(child.status))?;
            if current != Status::Resolved && current.may_become(Status::Resolved) {
                set_status(&mut tx, child.id, Status::Resolved, &caller.sub).await?;
                audit::record(
                    &mut tx,
                    &caller.sub,
                    "case.status_changed",
                    &child.id.to_string(),
                    json!({"from": current.as_str(), "to": "resolved", "broadcast_from": case}),
                )
                .await?;
                children_resolved += 1;
            }
        }
    }
    audit::record(
        &mut tx,
        &caller.sub,
        "case.broadcast",
        &case.to_string(),
        json!({"children_updated": children_updated, "children_resolved": children_resolved}),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({
        "children_updated": children_updated,
        "children_resolved": children_resolved,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftArticleInput {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    body: Option<String>,
}

/// Captures an unpublished draft knowledge article from a resolved or closed case's public
/// resolution note (strictly excluding internal notes and requiring human review to publish).
async fn draft_article(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
    Json(input): Json<DraftArticleInput>,
) -> Result<Response> {
    let case = parse_id(&case)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (found, access) = load(&mut tx, &caller, case, false).await?;
    if access != Access::Agent {
        return forbidden("only owning department staff may draft knowledge from a case");
    }
    let status = found["status"].as_str().unwrap_or("");
    if status != "resolved" && status != "closed" {
        return invalid("only resolved or closed cases can draft a knowledge article");
    }
    let title = input
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            found["subject"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or("Resolution guide")
        .chars()
        .take(200)
        .collect::<String>();
    let latest_public: Option<String> = sqlx::query_scalar(
        "SELECT body FROM comments WHERE case_id = $1 AND NOT internal ORDER BY created_at DESC LIMIT 1",
    )
    .bind(case)
    .fetch_optional(&mut *tx)
    .await?;
    let body = input
        .body
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| {
            latest_public
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        })
        .or_else(|| {
            found["description"]
                .as_str()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        });
    let Some(body) = body else {
        return invalid("case has no public resolution note or description; supply body");
    };
    let dept_key = found["department"].as_str().unwrap_or("");
    let dept_id: uuid::Uuid = sqlx::query_scalar("SELECT department_id FROM cases WHERE id = $1")
        .bind(case)
        .fetch_one(&mut *tx)
        .await?;
    let article_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO knowledge_articles \
           (department_id, title, body, published, translation_stale, source_case_id) \
         VALUES ($1, $2, $3, false, false, $4) RETURNING id",
    )
    .bind(dept_id)
    .bind(&title)
    .bind(&body)
    .bind(case)
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "article.created",
        &article_id.to_string(),
        json!({"department": dept_key, "source_case_id": case, "published": false}),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({
        "id": article_id,
        "title": title,
        "department": dept_key,
        "published": false,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkaroundInput {
    known_error: bool,
    #[serde(default)]
    workaround: Option<String>,
}

/// Records or updates a Known Error Database (KEDB) flag and approved workaround on a problem case.
async fn set_workaround(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
    Json(input): Json<WorkaroundInput>,
) -> Result<Response> {
    let case = parse_id(&case)?;
    let workaround = input
        .workaround
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if workaround.is_some_and(|w| w.chars().count() > 4000) {
        return invalid("workaround is at most 4000 characters");
    }
    if input.known_error && workaround.is_none() {
        return invalid("a known error requires a workaround description");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (found, access) = load(&mut tx, &caller, case, true).await?;
    if access != Access::Agent {
        return forbidden("only owning department staff may update known error workarounds");
    }
    if found["kind"] != "problem" {
        return invalid("known error workarounds apply only to problem cases");
    }
    sqlx::query("UPDATE cases SET known_error = $2, workaround = $3 WHERE id = $1")
        .bind(case)
        .bind(input.known_error)
        .bind(workaround)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "case.workaround_updated",
        &case.to_string(),
        json!({"known_error": input.known_error}),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({
        "known_error": input.known_error,
        "workaround": workaround,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PirInput {
    #[serde(default)]
    catalogue_key: Option<String>,
    #[serde(default)]
    runbook_key: Option<String>,
    #[serde(default)]
    subject: Option<String>,
}

/// Initiates an opt-in Post-Incident Review (PIR) on a resolved or closed major incident by
/// spawning a linked review/problem case (`caused_by`) and/or attaching a PIR runbook.
async fn initiate_pir(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
    Json(input): Json<PirInput>,
) -> Result<Response> {
    let case_id = parse_id(&case)?;
    let catalogue_key = input
        .catalogue_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let runbook_key = input
        .runbook_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if catalogue_key.is_none() && runbook_key.is_none() {
        return invalid("provide catalogue_key, runbook_key, or both");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (found, access) = load(&mut tx, &caller, case_id, true).await?;
    if access != Access::Agent {
        return forbidden("only owning department staff may initiate a post-incident review");
    }
    if found["major_incident"] != true {
        return invalid("post-incident reviews apply only to major incidents");
    }
    let status = found["status"].as_str().unwrap_or("");
    if status != "resolved" && status != "closed" {
        return invalid("resolve or close the major incident before initiating a PIR");
    }
    let mut pir_case_id: Option<uuid::Uuid> = None;
    let mut pir_case_number: Option<i64> = None;
    if let Some(cat) = catalogue_key {
        let num = found["number"].as_i64().unwrap_or(0);
        let subj = input
            .subject
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(
                || {
                    format!(
                        "Post-Incident Review: {}",
                        found["subject"].as_str().unwrap_or("Major incident")
                    )
                },
                ToOwned::to_owned,
            );
        let req = Request {
            catalogue_key: cat.to_owned(),
            subject: subj,
            description: format!("Post-Incident Review for Major Incident Case #{num}."),
            form: Map::new(),
            language: found["language"].as_str().map(ToOwned::to_owned),
        };
        let (new_id, new_num) = create(&mut tx, &caller.sub, &caller.sub, "portal", req).await?;
        sqlx::query(
            "INSERT INTO case_links (from_case, to_case, relation) VALUES ($1, $2, 'caused_by')",
        )
        .bind(new_id)
        .bind(case_id)
        .execute(&mut *tx)
        .await?;
        pir_case_id = Some(new_id);
        pir_case_number = Some(new_num);
    }
    let target_case = pir_case_id.unwrap_or(case_id);
    let steps_added = if let Some(rb) = runbook_key {
        super::runbooks::attach_in_tx(&mut tx, &caller, target_case, &found["form_data"], rb)
            .await?
    } else {
        0
    };
    audit::record(
        &mut tx,
        &caller.sub,
        "case.pir_initiated",
        &case_id.to_string(),
        json!({
            "pir_case_id": pir_case_id,
            "runbook_key": runbook_key,
            "steps_added": steps_added,
        }),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({
        "major_incident_id": case_id,
        "pir_case_id": pir_case_id,
        "pir_case_number": pir_case_number,
        "runbook_key": runbook_key,
        "steps_added": steps_added,
    }))
}

async fn record_resolution_note(
    tx: &mut db::Tx,
    case: uuid::Uuid,
    author: &str,
    note: &str,
) -> Result<()> {
    let comment_id = add_comment(tx, case, author, note.trim(), false).await?;
    audit::record(
        tx,
        author,
        "case.commented",
        &case.to_string(),
        json!({"comment_id": comment_id, "internal": false}),
    )
    .await
}

async fn responded(tx: &mut db::Tx, case: uuid::Uuid) -> Result<()> {
    sqlx::query(
        "UPDATE cases SET first_response_at = coalesce(first_response_at, now()) WHERE id = $1",
    )
    .bind(case)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Comment {
    body: String,
    #[serde(default)]
    internal: bool,
    #[serde(default)]
    email_reply: bool,
}

async fn comment(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
    headers: HeaderMap,
    Json(new): Json<Comment>,
) -> Result<Response> {
    let case = parse_id(&case)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (_, access) = load(&mut tx, &caller, case, true).await?;
    match access {
        Access::Agent => {}
        Access::Requester if !new.internal => {}
        _ => return forbidden("you may not add that comment"),
    }
    if new.email_reply && (new.internal || access != Access::Agent) {
        return forbidden("only a public comment by the owning department can be emailed");
    }
    let retry = Retry::check(&mut tx, &caller, &headers, ("comment", case, &new)).await?;
    if let Retry::Replay(_) = retry {
        return Ok(replay(format::empty_json()?));
    }
    let id = post_comment(
        &mut tx,
        case,
        &caller.sub,
        &new.body,
        new.internal,
        access == Access::Agent,
    )
    .await?;
    if new.email_reply {
        super::email::queue(&mut tx, case, id, &caller.sub).await?;
    }
    retry.save(&mut tx, case).await?;
    tx.commit().await?;
    format::empty_json()
}

/// A comment someone writes on a case, with all that goes with it: the text, the audit entry and,
/// from the staff who work the case (`agent`), its mentions and the first response.
pub(super) async fn post_comment(
    tx: &mut db::Tx,
    case: uuid::Uuid,
    author: &str,
    body: &str,
    internal: bool,
    agent: bool,
) -> Result<uuid::Uuid> {
    let id = add_comment(tx, case, author, body, internal).await?;
    if agent {
        record_mentions(tx, case, author, body).await?;
        if !internal {
            responded(tx, case).await?;
        }
    }
    let detail = json!({"internal": internal});
    audit::record(tx, author, "case.commented", &case.to_string(), detail).await?;
    Ok(id)
}

async fn add_comment(
    tx: &mut db::Tx,
    case: uuid::Uuid,
    author: &str,
    body: &str,
    internal: bool,
) -> Result<uuid::Uuid> {
    if body.trim().is_empty() {
        return invalid("a comment needs text");
    }
    Ok(sqlx::query_scalar("INSERT INTO comments (case_id, author, body, internal) VALUES ($1, $2, $3, $4) RETURNING id")
        .bind(case)
        .bind(author)
        .bind(body)
        .bind(internal)
        .fetch_one(&mut **tx)
        .await?)
}

/// Extracts up to 10 distinct `@username` mentions from a comment, ignoring email addresses and self.
fn extract_mentions(body: &str, author: &str) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for token in body.split_whitespace() {
        let Some(rest) = token.strip_prefix('@') else {
            continue;
        };
        let handle = rest.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']']);
        if handle.is_empty()
            || handle.len() > 64
            || handle.eq_ignore_ascii_case(author)
            || !handle
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        {
            continue;
        }
        let key = handle.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(handle.to_owned());
            if out.len() >= 10 {
                break;
            }
        }
    }
    out
}

/// Inserts `case.mentioned` inbox rows. Audience enforcement (`teams ? d.key`) happens inside
/// `inbox_for(who, teams)` at read time so unpermitted users never learn a restricted case exists.
async fn record_mentions(
    tx: &mut db::Tx,
    case: uuid::Uuid,
    author: &str,
    body: &str,
) -> Result<()> {
    for handle in extract_mentions(body, author) {
        let target: String = sqlx::query_scalar(
            "SELECT user_name FROM users WHERE active AND lower(user_name) = lower($1) LIMIT 1",
        )
        .bind(&handle)
        .fetch_optional(&mut **tx)
        .await?
        .unwrap_or(handle);
        if target == author {
            continue;
        }
        sqlx::query(
            "INSERT INTO notifications (case_id, kind, assignee, comment_author) \
             VALUES ($1, 'case.mentioned', $2, $3)",
        )
        .bind(case)
        .bind(&target)
        .bind(author)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// A receipt retry reads only the case number. A new reply appends one requester comment.
pub(super) async fn mail_case(
    tx: &mut db::Tx,
    requester: &Caller,
    case: uuid::Uuid,
    reply: Option<(&str, &str)>,
) -> Result<i64> {
    let (found, access) = load(tx, requester, case, reply.is_some()).await?;
    if access != Access::Requester || found["channel"] != "email" {
        return Err(Error::NotFound);
    }
    if let Some((gateway, body)) = reply {
        let resolved = found["status"] == "resolved";
        let thank_you = resolved && enterprise_service_management_domain::email::is_thank_you(body);
        let comment = add_comment(tx, case, &requester.sub, body, false).await?;
        let mut detail = json!({"internal":false,"channel":"email","comment_id":comment});
        if thank_you {
            detail["thank_you"] = json!(true);
        }
        audit::record(tx, gateway, "case.commented", &case.to_string(), detail).await?;
        if resolved && !thank_you {
            set_status(tx, case, Status::InProgress, &requester.sub).await?;
            audit::record(
                tx,
                gateway,
                "case.updated",
                &case.to_string(),
                json!({"status": "in_progress", "channel": "email"}),
            )
            .await?;
        }
    }
    found["number"].as_i64().ok_or(Error::NotFound)
}

/// Ready tasks of the caller's departments.
async fn my_tasks(
    State(ctx): State<AppContext>,
    caller: Caller,
    Query(page): Query<super::Page>,
) -> Result<Response> {
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (limit, offset) = page.bounds(200)?;
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT (to_jsonb(t) - 'tenant') || jsonb_build_object('department', d.key, 'case_number', c.number, \
           'approvals_count', (SELECT count(*) FROM task_votes v WHERE v.task_id = t.id AND v.decision = 'approve'), \
           'paused', (t.due_at > c.waiting_since) IS TRUE) FROM tasks t \
         JOIN departments d ON d.id = t.department_id JOIN cases c ON c.id = t.case_id \
         WHERE t.state = 'ready' AND $1::jsonb ? d.key \
           AND NOT EXISTS (SELECT 1 FROM task_votes v WHERE v.task_id = t.id AND v.voter = $4) \
           AND (CASE WHEN jsonb_array_length(t.approvers) > 0 \
                THEN c.requester <> $4 AND EXISTS (SELECT 1 FROM jsonb_array_elements_text(t.approvers) a(who) WHERE approval_allowed(t.department_id, a.who, $4)) \
                ELSE t.approver IS NULL OR (c.requester <> $4 AND approval_allowed(t.department_id, t.approver, $4)) END) \
         ORDER BY t.due_at NULLS LAST, c.number, t.position, t.id LIMIT $2 OFFSET $3",
    )
    .bind(caller.departments_json())
    .bind(limit)
    .bind(offset)
    .bind(&caller.sub)
    .fetch_all(&mut *tx)
    .await?;
    format::json(rows)
}

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Decision {
    Done,
    Approve,
    Reject,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Completion {
    decision: Decision,
    #[serde(default)]
    note: String,
}

async fn replay_task(
    tx: &mut db::Tx,
    case: uuid::Uuid,
    key: &str,
    caller: &Caller,
) -> Result<Response> {
    let allowed: bool = sqlx::query_scalar(
        "SELECT CASE WHEN jsonb_array_length(approvers) > 0 \
             THEN EXISTS (SELECT 1 FROM jsonb_array_elements_text(approvers) a(who) WHERE approval_allowed(department_id, a.who, $3)) \
             ELSE approval_allowed(department_id, approver, $3) END \
         FROM tasks WHERE case_id = $1 AND key = $2",
    )
    .bind(case)
    .bind(key)
    .bind(&caller.sub)
    .fetch_one(&mut **tx)
    .await?;
    if !allowed {
        return forbidden("only an eligible approver or their current deputy can decide");
    }
    Ok(replay(format::empty_json()?))
}

/// Checks pool/named approver eligibility and records a quorum vote when `quorum > 1`.
/// Returns `Ok(Some(response))` if the vote was recorded and the step still awaits further quorum votes.
async fn check_quorum_vote(
    tx: &mut db::Tx,
    case: uuid::Uuid,
    key: &str,
    task: &Value,
    caller: &Caller,
    done: &Completion,
) -> Result<Option<Value>> {
    let eligible: bool = sqlx::query_scalar(
        "SELECT CASE WHEN jsonb_array_length(approvers) > 0 \
             THEN EXISTS (SELECT 1 FROM jsonb_array_elements_text(approvers) a(who) WHERE approval_allowed(department_id, a.who, $3)) \
             ELSE approval_allowed(department_id, approver, $3) END \
         FROM tasks WHERE case_id = $1 AND key = $2",
    )
    .bind(case)
    .bind(key)
    .bind(&caller.sub)
    .fetch_one(&mut **tx)
    .await?;
    if !eligible {
        return forbidden("only an eligible approver or their current deputy can decide");
    }
    let quorum = task["quorum"].as_i64().unwrap_or(1);
    if quorum <= 1 || done.decision == Decision::Reject {
        return Ok(None);
    }
    let task_id: uuid::Uuid = task["id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or(Error::NotFound)?;
    let inserted = sqlx::query(
        "INSERT INTO task_votes (task_id, voter, decision, note) \
         VALUES ($1, $2, 'approve', nullif($3, '')) ON CONFLICT (tenant, task_id, voter) DO NOTHING",
    )
    .bind(task_id)
    .bind(&caller.sub)
    .bind(&done.note)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    if inserted == 0 {
        return invalid("you have already voted on this approval");
    }
    let votes: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM task_votes WHERE task_id = $1 AND decision = 'approve'",
    )
    .bind(task_id)
    .fetch_one(&mut **tx)
    .await?;
    audit::record(
        tx,
        &caller.sub,
        "approval.voted",
        &case.to_string(),
        json!({"case_id": case, "task": key, "votes": votes, "quorum": quorum}),
    )
    .await?;
    if votes < quorum {
        return Ok(Some(json!({
            "status": "pending_quorum",
            "votes": votes,
            "quorum": quorum,
        })));
    }
    Ok(None)
}

#[allow(clippy::too_many_arguments)]
async fn finalize_task_transition(
    tx: &mut db::Tx,
    case: uuid::Uuid,
    found: &Value,
    tasks: &[Value],
    task: &Value,
    key: &str,
    approval: bool,
    state: StepState,
    actor: &str,
) -> Result<()> {
    let action = if approval {
        "approval.decided"
    } else {
        "task.completed"
    };
    let detail = json!({"case_id": case, "task": key, "state": state.as_str()});
    let mut record = detail.clone();
    if let Some(approver) = task["approver"].as_str()
        && approver != actor
    {
        record["on_behalf_of"] = approver.into();
    }
    audit::record(tx, actor, action, &case.to_string(), record).await?;
    jobs::publish(tx, action, &detail).await?;
    responded(tx, case).await?;
    // A step finished on a case that is already over never brings the case back.
    let over = matches!(
        found["status"].as_str(),
        Some("closed" | "cancelled" | "rejected")
    );
    if state == StepState::Rejected {
        skip_open_tasks(tx, case).await?;
        if !over {
            set_status(tx, case, Status::Rejected, actor).await?;
        }
    } else {
        advance(tx, case, tasks, key).await?;
        let open: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM tasks WHERE case_id = $1 AND state IN ('pending', 'ready')",
        )
        .bind(case)
        .fetch_one(&mut **tx)
        .await?;
        // Finishing the tasks is not the resolution note a critical hazard asks for: the case stays
        // open for an agent to resolve with one.
        if over {
            return Ok(());
        }
        if open == 0 && !needs_resolution_note(found) {
            set_status(tx, case, Status::Resolved, actor).await?;
        } else if found["status"] == "new" || (open == 0 && found["status"] == "waiting") {
            set_status(tx, case, Status::InProgress, actor).await?;
        }
    }
    Ok(())
}

/// Completes work, or decides an approval. Releases what waited on it, and finishes the case when
/// nothing is left.
async fn complete(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path((case, key)): Path<(String, String)>,
    headers: HeaderMap,
    Json(done): Json<Completion>,
) -> Result<Response> {
    let case = parse_id(&case)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    // The row lock makes completions of one case take turns.
    let (found, _) = load(&mut tx, &caller, case, true).await?;
    let text = case.to_string();
    let tasks = db::rows(
        &mut tx,
        "SELECT (to_jsonb(t) - 'tenant') || jsonb_build_object('department', d.key) FROM tasks t \
         JOIN departments d ON d.id = t.department_id WHERE t.case_id = $1::uuid ORDER BY t.position",
        &[&text],
    )
    .await?;
    let Some(task) = tasks.iter().find(|t| t["key"] == key.as_str()) else {
        return Err(Error::NotFound);
    };
    if !task["department"]
        .as_str()
        .is_some_and(|d| caller.works_in(d))
    {
        return forbidden("the task belongs to another department");
    }
    let retry = Retry::check(&mut tx, &caller, &headers, ("complete", case, &key, &done)).await?;
    if let Retry::Replay(_) = retry {
        return replay_task(&mut tx, case, &key, &caller).await;
    }
    if task["state"] != "ready" {
        return invalid("the task is not ready");
    }
    let approval = task["kind"] == "approval";
    if approval == (done.decision == Decision::Done) {
        return invalid(if approval {
            "an approval is approved or rejected"
        } else {
            "work is done, not approved"
        });
    }
    if approval && found["requester"].as_str() == Some(&caller.sub) {
        return forbidden("you cannot approve your own request");
    }
    if approval
        && let Some(pending) = check_quorum_vote(&mut tx, case, &key, task, &caller, &done).await?
    {
        responded(&mut tx, case).await?;
        retry.save(&mut tx, case).await?;
        tx.commit().await?;
        return format::json(pending);
    }
    let state = if done.decision == Decision::Reject {
        StepState::Rejected
    } else {
        StepState::Done
    };
    if found["status"] == "waiting" {
        resume_tasks(&mut tx, case, Some(&key)).await?;
    }
    let changed = sqlx::query(
        "UPDATE tasks SET state = $3, completed_at = now(), completed_by = $4, note = nullif($5, '') \
         WHERE case_id = $1 AND key = $2 \
           AND CASE WHEN jsonb_array_length(approvers) > 0 \
               THEN EXISTS (SELECT 1 FROM jsonb_array_elements_text(approvers) a(who) WHERE approval_allowed(department_id, a.who, $4)) \
               ELSE approval_allowed(department_id, approver, $4) END",
    )
    .bind(case)
    .bind(&key)
    .bind(state.as_str())
    .bind(&caller.sub)
    .bind(&done.note)
    .execute(&mut *tx)
    .await?;
    if changed.rows_affected() == 0 {
        return forbidden("only the named approver or their current deputy can decide");
    }
    finalize_task_transition(
        &mut tx,
        case,
        &found,
        &tasks,
        task,
        &key,
        approval,
        state,
        &caller.sub,
    )
    .await?;
    retry.save(&mut tx, case).await?;
    tx.commit().await?;
    format::empty_json()
}

async fn advance(tx: &mut db::Tx, case: uuid::Uuid, tasks: &[Value], finished: &str) -> Result<()> {
    let mut steps = Vec::with_capacity(tasks.len());
    for t in tasks {
        steps.push(serde_json::from_value::<Step>(json!({
            "key": t["key"], "title": t["title"], "department": t["department"], "depends_on": t["depends_on"],
        }))?);
    }
    let mut states = BTreeMap::new();
    for (step, task) in steps.iter().zip(tasks) {
        let state: StepState = serde_json::from_value(task["state"].clone())?;
        let state = if step.key == finished {
            StepState::Done
        } else {
            state
        };
        states.insert(step.key.as_str(), state);
    }
    workflow::release(&steps, &mut states);
    let priority: String = sqlx::query_scalar("SELECT priority FROM cases WHERE id = $1")
        .bind(case)
        .fetch_one(&mut **tx)
        .await?;
    let now = Timestamp::now();
    for (step, task) in steps.iter().zip(tasks) {
        if task["state"] == "pending" && states.get(step.key.as_str()) == Some(&StepState::Ready) {
            let dept = super::admin::department_id(tx, &step.department).await?;
            let ola_due = ola_deadline(tx, dept, &priority, now).await?;
            sqlx::query(
                "UPDATE tasks SET state = 'ready', due_at = now() + make_interval(hours => due_hours), \
                   ola_due_at = $3::timestamptz \
                 WHERE case_id = $1 AND key = $2",
            )
            .bind(case)
            .bind(&step.key)
            .bind(ola_due)
            .execute(&mut **tx)
            .await?;
        }
    }
    Ok(())
}
