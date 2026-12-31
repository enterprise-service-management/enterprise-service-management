//! Test-to-production declarative tenant configuration promotion (spec §15).
//!
//! Exports and idempotently imports portable tenant configuration (languages, departments,
//! workflows, catalogue items, SLA/default SLA/OLA policies, runbooks, and guided flows)
//! with `dry_run` preview support. Strictly excludes cases, comments, users, audit logs,
//! and all signing secrets or API keys.

use axa::prelude::*;
use enterprise_service_management_domain::{form, workflow};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::invalid;
use crate::{audit, auth::Caller, db};

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/api")
        .add("/config/export", get(export_config))
        .add("/config/import", post(import_config))
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LanguagesBundle {
    primary_language: String,
    #[serde(default)]
    secondary_language: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DepartmentBundle {
    key: String,
    name: String,
    /// Left out, an existing department keeps what it has; a new one is open.
    #[serde(default)]
    restricted: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkflowBundle {
    key: String,
    name: String,
    steps: Vec<workflow::Step>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogueBundle {
    key: String,
    name: String,
    department: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    secondary_name: Option<String>,
    #[serde(default)]
    secondary_description: Option<String>,
    #[serde(default = "default_kind")]
    kind: String,
    #[serde(default)]
    form: Vec<form::Field>,
    #[serde(default)]
    routing: Value,
    #[serde(default)]
    workflow_key: Option<String>,
    #[serde(default = "default_priority")]
    priority: String,
    #[serde(default = "yes")]
    active: bool,
}

fn default_kind() -> String {
    "request".to_owned()
}
fn default_priority() -> String {
    "normal".to_owned()
}
fn yes() -> bool {
    true
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SlaBundle {
    department: String,
    priority: String,
    response_minutes: i32,
    resolve_minutes: i32,
    #[serde(default = "default_warn")]
    warn_percent: i32,
    #[serde(default)]
    calendar: Option<Value>,
}

fn default_warn() -> i32 {
    80
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DefaultSlaBundle {
    priority: String,
    response_minutes: i32,
    resolve_minutes: i32,
    #[serde(default = "default_warn")]
    warn_percent: i32,
    #[serde(default)]
    calendar: Option<Value>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OlaBundle {
    department: String,
    priority: String,
    target_minutes: i32,
    #[serde(default)]
    calendar: Option<Value>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RunbookBundle {
    key: String,
    title: String,
    #[serde(default)]
    description: String,
    department: String,
    steps: Value,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FlowBundle {
    key: String,
    title: String,
    #[serde(default)]
    description: String,
    department: String,
    #[serde(default)]
    fallback_catalogue_key: Option<String>,
    start_node: String,
    nodes: Value,
    #[serde(default = "yes")]
    published: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigBundle {
    schema_version: u32,
    #[serde(default)]
    languages: Option<LanguagesBundle>,
    #[serde(default)]
    departments: Vec<DepartmentBundle>,
    #[serde(default)]
    workflows: Vec<WorkflowBundle>,
    #[serde(default)]
    catalogue: Vec<CatalogueBundle>,
    #[serde(default)]
    sla_policies: Vec<SlaBundle>,
    #[serde(default)]
    default_sla_policies: Vec<DefaultSlaBundle>,
    #[serde(default)]
    ola_policies: Vec<OlaBundle>,
    #[serde(default)]
    runbooks: Vec<RunbookBundle>,
    #[serde(default)]
    flows: Vec<FlowBundle>,
}

async fn export_policies_and_templates(
    tx: &mut db::Tx,
) -> Result<(Vec<Value>, Vec<Value>, Vec<Value>, Vec<Value>, Vec<Value>)> {
    let sla_policies: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object( \
           'department', d.key, 'priority', p.priority, 'response_minutes', p.response_minutes, \
           'resolve_minutes', p.resolve_minutes, 'warn_percent', p.warn_percent, 'calendar', p.calendar) \
         FROM sla_policies p JOIN departments d ON d.id = p.department_id ORDER BY d.key, p.priority",
    )
    .fetch_all(&mut **tx)
    .await?;
    let default_sla_policies: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object( \
           'priority', priority, 'response_minutes', response_minutes, \
           'resolve_minutes', resolve_minutes, 'warn_percent', warn_percent, 'calendar', calendar) \
         FROM default_sla_policies ORDER BY priority",
    )
    .fetch_all(&mut **tx)
    .await?;
    let ola_policies: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object( \
           'department', d.key, 'priority', p.priority, 'target_minutes', p.target_minutes, \
           'calendar', p.calendar) \
         FROM ola_policies p JOIN departments d ON d.id = p.department_id ORDER BY d.key, p.priority",
    )
    .fetch_all(&mut **tx)
    .await?;
    let runbooks: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object( \
           'key', r.key, 'title', r.title, 'description', r.description, \
           'department', d.key, 'steps', r.steps) \
         FROM runbooks r JOIN departments d ON d.id = r.department_id ORDER BY r.key",
    )
    .fetch_all(&mut **tx)
    .await?;
    let flows: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object( \
           'key', f.key, 'title', f.title, 'description', f.description, \
           'department', d.key, 'fallback_catalogue_key', f.fallback_catalogue_key, \
           'start_node', f.start_node, 'nodes', f.nodes, 'published', f.published) \
         FROM guided_flows f JOIN departments d ON d.id = f.department_id ORDER BY f.key",
    )
    .fetch_all(&mut **tx)
    .await?;
    Ok((
        sla_policies,
        default_sla_policies,
        ola_policies,
        runbooks,
        flows,
    ))
}

async fn export_config(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    caller.require_admin()?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;

    let (primary_language, secondary_language): (String, Option<String>) = sqlx::query_as(
        "SELECT primary_language, secondary_language FROM tenants WHERE id = current_setting('esm.tenant')",
    )
    .fetch_one(&mut *tx)
    .await?;

    let departments: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('key', key, 'name', name, 'restricted', restricted) \
         FROM departments ORDER BY key",
    )
    .fetch_all(&mut *tx)
    .await?;

    let workflows: Vec<Value> = sqlx::query_scalar(
        "SELECT DISTINCT ON (key) jsonb_build_object('key', key, 'name', name, 'steps', steps) \
         FROM workflows ORDER BY key, version DESC",
    )
    .fetch_all(&mut *tx)
    .await?;

    let catalogue: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object( \
           'key', c.key, 'name', c.name, 'department', d.key, 'description', c.description, \
           'secondary_name', c.secondary_name, 'secondary_description', c.secondary_description, \
           'kind', c.kind, 'form', c.form, 'routing', c.routing, 'workflow_key', c.workflow_key, \
           'priority', c.priority, 'active', c.active) \
         FROM catalogue_items c JOIN departments d ON d.id = c.department_id ORDER BY c.key",
    )
    .fetch_all(&mut *tx)
    .await?;

    let (sla_policies, default_sla_policies, ola_policies, runbooks, flows) =
        export_policies_and_templates(&mut tx).await?;

    audit::record(
        &mut tx,
        &caller.sub,
        "config.exported",
        &caller.tenant,
        json!({
            "departments": departments.len(),
            "workflows": workflows.len(),
            "catalogue": catalogue.len(),
        }),
    )
    .await?;
    tx.commit().await?;

    format::json(json!({
        "schema_version": 1,
        "exported_at": jiff::Timestamp::now().to_string(),
        "languages": {
            "primary_language": primary_language,
            "secondary_language": secondary_language,
        },
        "departments": departments,
        "workflows": workflows,
        "catalogue": catalogue,
        "sla_policies": sla_policies,
        "default_sla_policies": default_sla_policies,
        "ola_policies": ola_policies,
        "runbooks": runbooks,
        "flows": flows,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportRequest {
    #[serde(default)]
    dry_run: bool,
    bundle: ConfigBundle,
}

fn validate_bundle(bundle: &ConfigBundle) -> Result<()> {
    if bundle.schema_version != 1 {
        return invalid("unsupported bundle schema_version (expected 1)");
    }
    for w in &bundle.workflows {
        let problems = workflow::check(&w.steps);
        if !problems.is_empty() {
            return invalid(format!("workflow '{}': {}", w.key, problems.join("; ")));
        }
    }
    for c in &bundle.catalogue {
        let problems = form::check_definition(&c.form);
        if !problems.is_empty() {
            return invalid(format!(
                "catalogue '{}': {}",
                c.key,
                problems
                    .iter()
                    .map(|(k, p)| format!("{k}: {p}"))
                    .collect::<Vec<_>>()
                    .join("; ")
            ));
        }
    }
    Ok(())
}

async fn dept_id_of(tx: &mut db::Tx, key: &str) -> Result<Uuid> {
    let id: Option<Uuid> = sqlx::query_scalar("SELECT id FROM departments WHERE key = $1")
        .bind(key)
        .fetch_optional(&mut **tx)
        .await?;
    id.ok_or_else(|| {
        Error::CustomError(
            axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            axa::error::ErrorDetail::new("invalid", format!("unknown department '{key}'")),
        )
    })
}

async fn apply_policies_and_templates(tx: &mut db::Tx, bundle: &ConfigBundle) -> Result<()> {
    for sla in &bundle.sla_policies {
        let dept = dept_id_of(tx, &sla.department).await?;
        sqlx::query(
            "INSERT INTO sla_policies (department_id, priority, response_minutes, resolve_minutes, warn_percent, calendar) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT (tenant, department_id, priority) DO UPDATE SET \
               response_minutes = EXCLUDED.response_minutes, resolve_minutes = EXCLUDED.resolve_minutes, \
               warn_percent = EXCLUDED.warn_percent, calendar = EXCLUDED.calendar",
        )
        .bind(dept)
        .bind(&sla.priority)
        .bind(sla.response_minutes)
        .bind(sla.resolve_minutes)
        .bind(sla.warn_percent)
        .bind(&sla.calendar)
        .execute(&mut **tx)
        .await?;
    }
    for def in &bundle.default_sla_policies {
        sqlx::query(
            "INSERT INTO default_sla_policies (priority, response_minutes, resolve_minutes, warn_percent, calendar) \
             VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (tenant, priority) DO UPDATE SET \
               response_minutes = EXCLUDED.response_minutes, resolve_minutes = EXCLUDED.resolve_minutes, \
               warn_percent = EXCLUDED.warn_percent, calendar = EXCLUDED.calendar",
        )
        .bind(&def.priority)
        .bind(def.response_minutes)
        .bind(def.resolve_minutes)
        .bind(def.warn_percent)
        .bind(&def.calendar)
        .execute(&mut **tx)
        .await?;
    }
    for ola in &bundle.ola_policies {
        let dept = dept_id_of(tx, &ola.department).await?;
        sqlx::query(
            "INSERT INTO ola_policies (department_id, priority, target_minutes, calendar) \
             VALUES ($1, $2, $3, $4) \
             ON CONFLICT (tenant, department_id, priority) DO UPDATE SET \
               target_minutes = EXCLUDED.target_minutes, calendar = EXCLUDED.calendar",
        )
        .bind(dept)
        .bind(&ola.priority)
        .bind(ola.target_minutes)
        .bind(&ola.calendar)
        .execute(&mut **tx)
        .await?;
    }
    for rb in &bundle.runbooks {
        let dept = dept_id_of(tx, &rb.department).await?;
        sqlx::query(
            "INSERT INTO runbooks (key, title, description, department_id, steps) \
             VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (tenant, key) DO UPDATE SET \
               title = EXCLUDED.title, description = EXCLUDED.description, \
               department_id = EXCLUDED.department_id, steps = EXCLUDED.steps",
        )
        .bind(&rb.key)
        .bind(&rb.title)
        .bind(&rb.description)
        .bind(dept)
        .bind(&rb.steps)
        .execute(&mut **tx)
        .await?;
    }
    for fl in &bundle.flows {
        let dept = dept_id_of(tx, &fl.department).await?;
        sqlx::query(
            "INSERT INTO guided_flows \
               (key, title, description, department_id, fallback_catalogue_key, start_node, nodes, published) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
             ON CONFLICT (tenant, key) DO UPDATE SET \
               title = EXCLUDED.title, description = EXCLUDED.description, \
               department_id = EXCLUDED.department_id, \
               fallback_catalogue_key = EXCLUDED.fallback_catalogue_key, \
               start_node = EXCLUDED.start_node, nodes = EXCLUDED.nodes, published = EXCLUDED.published",
        )
        .bind(&fl.key)
        .bind(&fl.title)
        .bind(&fl.description)
        .bind(dept)
        .bind(&fl.fallback_catalogue_key)
        .bind(&fl.start_node)
        .bind(&fl.nodes)
        .bind(fl.published)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// Creates or changes the bundle's departments and says how many that was. Lifting a restriction
/// would show the department's cases to the importer, so only a member of it may.
async fn apply_departments(
    tx: &mut db::Tx,
    caller: &Caller,
    departments: &[DepartmentBundle],
) -> Result<usize> {
    let mut changed = 0;
    for d in departments {
        let restricted: Option<bool> =
            sqlx::query_scalar("SELECT restricted FROM departments WHERE key = $1 FOR UPDATE")
                .bind(&d.key)
                .fetch_optional(&mut **tx)
                .await?;
        if restricted == Some(true) && d.restricted == Some(false) && !caller.works_in(&d.key) {
            return invalid(format!(
                "department '{}': only a member of it can lift its restriction",
                d.key
            ));
        }
        let done = sqlx::query(
            "INSERT INTO departments AS d (key, name, restricted) \
             VALUES ($1, $2, coalesce($3, false)) \
             ON CONFLICT (tenant, key) DO UPDATE SET \
               name = EXCLUDED.name, restricted = coalesce($3, d.restricted) \
             WHERE (d.name, d.restricted) IS DISTINCT FROM (EXCLUDED.name, coalesce($3, d.restricted))",
        )
        .bind(&d.key)
        .bind(&d.name)
        .bind(d.restricted)
        .execute(&mut **tx)
        .await?;
        changed += usize::from(done.rows_affected() > 0);
    }
    Ok(changed)
}

async fn apply_core_entities(tx: &mut db::Tx, b: &ConfigBundle) -> Result<usize> {
    if let Some(ref lang) = b.languages {
        sqlx::query(
            "UPDATE tenants SET primary_language = $1, secondary_language = $2 \
             WHERE id = current_setting('esm.tenant')",
        )
        .bind(&lang.primary_language)
        .bind(&lang.secondary_language)
        .execute(&mut **tx)
        .await?;
    }
    let mut workflows_published = 0_usize;
    for w in &b.workflows {
        let steps_json = serde_json::to_value(&w.steps)?;
        let latest: Option<(String, Value)> = sqlx::query_as(
            "SELECT name, steps FROM workflows WHERE key = $1 ORDER BY version DESC LIMIT 1",
        )
        .bind(&w.key)
        .fetch_optional(&mut **tx)
        .await?;
        if latest
            .as_ref()
            .is_none_or(|(n, s)| n != &w.name || s != &steps_json)
        {
            sqlx::query(
                "INSERT INTO workflows (key, version, name, steps) \
                 SELECT $1, coalesce(max(version), 0) + 1, $2, $3 FROM workflows WHERE key = $1",
            )
            .bind(&w.key)
            .bind(&w.name)
            .bind(sqlx::types::Json(&w.steps))
            .execute(&mut **tx)
            .await?;
            workflows_published += 1;
        }
    }
    for c in &b.catalogue {
        let dept = dept_id_of(tx, &c.department).await?;
        sqlx::query(
            "INSERT INTO catalogue_items \
               (department_id, key, name, description, secondary_name, secondary_description, \
                translation_stale, kind, form, routing, workflow_key, priority, active) \
             VALUES ($1, $2, $3, $4, $5, $6, false, $7, $8, $9, $10, $11, $12) \
             ON CONFLICT (tenant, key) DO UPDATE SET \
               department_id = EXCLUDED.department_id, name = EXCLUDED.name, \
               description = EXCLUDED.description, secondary_name = EXCLUDED.secondary_name, \
               secondary_description = EXCLUDED.secondary_description, translation_stale = false, \
               kind = EXCLUDED.kind, form = EXCLUDED.form, routing = EXCLUDED.routing, \
               workflow_key = EXCLUDED.workflow_key, priority = EXCLUDED.priority, active = EXCLUDED.active",
        )
        .bind(dept)
        .bind(&c.key)
        .bind(&c.name)
        .bind(&c.description)
        .bind(&c.secondary_name)
        .bind(&c.secondary_description)
        .bind(&c.kind)
        .bind(sqlx::types::Json(&c.form))
        .bind(&c.routing)
        .bind(&c.workflow_key)
        .bind(&c.priority)
        .bind(c.active)
        .execute(&mut **tx)
        .await?;
    }
    Ok(workflows_published)
}

async fn import_config(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(input): Json<ImportRequest>,
) -> Result<Response> {
    caller.require_admin()?;
    let b = &input.bundle;
    validate_bundle(b)?;

    if !input.dry_run {
        sqlx::query("INSERT INTO tenants (id) VALUES ($1) ON CONFLICT DO NOTHING")
            .bind(&caller.tenant)
            .execute(&ctx.db)
            .await?;
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let departments = apply_departments(&mut tx, &caller, &b.departments).await?;
    let workflows_published = apply_core_entities(&mut tx, b).await?;
    apply_policies_and_templates(&mut tx, b).await?;

    let summary = json!({
        "departments": departments,
        "workflows_published": workflows_published,
        "catalogue": b.catalogue.len(),
        "sla_policies": b.sla_policies.len(),
        "default_sla_policies": b.default_sla_policies.len(),
        "ola_policies": b.ola_policies.len(),
        "runbooks": b.runbooks.len(),
        "flows": b.flows.len(),
    });
    if input.dry_run {
        tx.rollback().await?;
    } else {
        audit::record(
            &mut tx,
            &caller.sub,
            "config.imported",
            &caller.tenant,
            summary.clone(),
        )
        .await?;
        tx.commit().await?;
    }
    format::json(json!({
        "dry_run": input.dry_run,
        "summary": summary,
    }))
}
