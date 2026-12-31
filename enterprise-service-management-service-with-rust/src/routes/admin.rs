//! Tenant configuration: departments, workflows, catalogue, SLA policies, assets and webhooks.

use axa::prelude::*;
use base64::Engine;
use enterprise_service_management_domain::{
    case::Priority,
    form::{self, Field},
    rules::RoutingRule,
    sla::{self, Calendar},
    workflow::{self, Step},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{id as parse_id, invalid};
use crate::{audit, auth::Caller, db};

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/api")
        .add("/me", get(me))
        .add("/languages", get(languages).put(set_languages))
        .add("/departments", get(departments).post(add_department))
        .add("/workflows", get(workflows).post(publish_workflow))
        .add("/catalogue", get(catalogue).post(put_item))
        .add("/catalogue/{key}", delete(remove_item))
        .add("/sla-policies", get(policies).put(put_policy))
        .add(
            "/sla-policies/defaults",
            get(default_policies).put(put_default_policy),
        )
        .add("/ola-policies", get(ola_policies).put(put_ola_policy))
        .add("/assets", get(assets).post(add_asset))
        .add("/assets/sync", post(sync_assets))
        .add("/assets/{id}", put(edit_asset))
        .add("/assets/{id}/cases", get(asset_cases))
        .add(
            "/assets/{id}/dependencies",
            get(asset_dependencies).post(add_asset_dependency),
        )
        .add(
            "/assets/{id}/dependencies/{target}",
            delete(remove_asset_dependency),
        )
        .add("/users", get(users))
        .add("/webhooks", get(webhooks).post(add_webhook))
        .add("/webhooks/{id}", put(edit_webhook).delete(remove_webhook))
}

async fn me(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let unread = super::notifications::unread(&mut tx, &caller).await?;
    format::json(json!({
        "unread_notifications": unread,
        "sub": caller.sub, "tenant": caller.tenant, "departments": caller.departments, "admin": caller.admin,
    }))
}

pub(super) fn valid_lang(code: &str) -> bool {
    let len = code.len();
    (2..=5).contains(&len)
        && code.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
        && !code.starts_with('-')
        && !code.ends_with('-')
}

async fn languages(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (primary, secondary): (String, Option<String>) = sqlx::query_as(
        "SELECT primary_language, secondary_language FROM tenants WHERE id = current_setting('esm.tenant')",
    )
    .fetch_one(&mut *tx)
    .await?;
    format::json(json!({
        "primary_language": primary,
        "secondary_language": secondary,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LanguageSettings {
    primary_language: String,
    #[serde(default)]
    secondary_language: Option<String>,
}

async fn set_languages(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(input): Json<LanguageSettings>,
) -> Result<Response> {
    caller.require_admin()?;
    let primary = input.primary_language.trim().to_ascii_lowercase();
    if !valid_lang(&primary) {
        return invalid("primary_language must be a lowercase language code (e.g. en, cy, fr)");
    }
    let secondary = input
        .secondary_language
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    if let Some(sec) = &secondary {
        if !valid_lang(sec) {
            return invalid("secondary_language must be a lowercase language code");
        }
        if sec == &primary {
            return invalid("secondary_language must differ from primary_language");
        }
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    sqlx::query(
        "UPDATE tenants SET primary_language = $1, secondary_language = $2 \
         WHERE id = current_setting('esm.tenant')",
    )
    .bind(&primary)
    .bind(secondary.as_deref())
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "tenant.languages_updated",
        &caller.tenant,
        json!({"primary_language": primary, "secondary_language": secondary}),
    )
    .await?;
    tx.commit().await?;
    format::empty_json()
}

async fn list(ctx: &AppContext, caller: &Caller, query: &'static str) -> Result<Response> {
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    format::json(db::rows(&mut tx, query, &[]).await?)
}

async fn departments(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    list(
        &ctx,
        &caller,
        "SELECT to_jsonb(d) - 'tenant' FROM departments d ORDER BY key",
    )
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewDepartment {
    key: String,
    name: String,
    #[serde(default)]
    restricted: bool,
}

async fn add_department(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(new): Json<NewDepartment>,
) -> Result<Response> {
    caller.require_admin()?;
    let (key, name) = (new.key.trim(), new.name.trim());
    if key.is_empty() || name.is_empty() {
        return invalid("key and name are required");
    }
    // The first department creates the tenant.
    sqlx::query("INSERT INTO tenants (id) VALUES ($1) ON CONFLICT DO NOTHING")
        .bind(&caller.tenant)
        .execute(&ctx.db)
        .await?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let id: Option<uuid::Uuid> = sqlx::query_scalar(
        "INSERT INTO departments (key, name, restricted) VALUES ($1, $2, $3) \
         ON CONFLICT (tenant, key) DO NOTHING RETURNING id",
    )
    .bind(key)
    .bind(name)
    .bind(new.restricted)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(id) = id else {
        return invalid(format!("there is already a department '{key}'"));
    };
    audit::record(
        &mut tx,
        &caller.sub,
        "department.created",
        &id.to_string(),
        json!({"key": key, "restricted": new.restricted}),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({"id": id}))
}

/// The id of a department by key.
pub(super) async fn department_id(tx: &mut db::Tx, key: &str) -> Result<uuid::Uuid> {
    match sqlx::query_scalar("SELECT id FROM departments WHERE key = $1")
        .bind(key)
        .fetch_optional(&mut **tx)
        .await?
    {
        Some(id) => Ok(id),
        None => invalid(format!("no department '{key}'")),
    }
}

async fn workflows(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    list(
        &ctx,
        &caller,
        "SELECT to_jsonb(w) - 'tenant' FROM workflows w ORDER BY key, version DESC",
    )
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewWorkflow {
    key: String,
    name: String,
    steps: Vec<Step>,
}

/// Publishes the next version. Open cases keep the steps they started with.
async fn publish_workflow(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(new): Json<NewWorkflow>,
) -> Result<Response> {
    caller.require_admin()?;
    let problems = workflow::check(&new.steps);
    if !problems.is_empty() {
        return invalid(problems.join("; "));
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    for step in &new.steps {
        department_id(&mut tx, &step.department).await?;
    }
    let version: i32 = sqlx::query_scalar(
        "INSERT INTO workflows (key, version, name, steps) \
         SELECT $1, coalesce(max(version), 0) + 1, $2, $3 FROM workflows WHERE key = $1 RETURNING version",
    )
    .bind(&new.key)
    .bind(&new.name)
    .bind(sqlx::types::Json(&new.steps))
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "workflow.published",
        &new.key,
        json!({"version": version}),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({"key": new.key, "version": version}))
}

#[derive(Deserialize)]
struct CatalogueFilter {
    #[serde(default)]
    all: bool,
}

/// Active items; with `all`, which is for administrators, inactive ones too.
async fn catalogue(
    State(ctx): State<AppContext>,
    caller: Caller,
    Query(filter): Query<CatalogueFilter>,
) -> Result<Response> {
    if filter.all {
        caller.require_admin()?;
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT (to_jsonb(c) - 'tenant') || jsonb_build_object('department', d.key, 'department_name', d.name) \
         FROM catalogue_items c JOIN departments d ON d.id = c.department_id WHERE c.active OR $1 \
         ORDER BY d.key, c.name",
    )
    .bind(filter.all)
    .fetch_all(&mut *tx)
    .await?;
    format::json(rows)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    key: String,
    name: String,
    department: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    secondary_name: Option<String>,
    #[serde(default)]
    secondary_description: Option<String>,
    #[serde(default = "request_kind")]
    kind: String,
    #[serde(default)]
    form: Vec<Field>,
    #[serde(default)]
    routing: Vec<RoutingRule>,
    workflow_key: Option<String>,
    #[serde(default)]
    priority: Priority,
    #[serde(default = "yes")]
    active: bool,
}

fn request_kind() -> String {
    "request".into()
}

fn yes() -> bool {
    true
}

#[derive(sqlx::FromRow)]
struct ExistingCatalogueText {
    name: String,
    description: String,
    secondary_name: Option<String>,
    secondary_description: Option<String>,
    translation_stale: bool,
}

async fn resolve_catalogue_translation(
    tx: &mut db::Tx,
    item: &Item,
) -> Result<(Option<String>, Option<String>, bool)> {
    let existing: Option<ExistingCatalogueText> = sqlx::query_as(
        "SELECT name, description, secondary_name, secondary_description, translation_stale \
         FROM catalogue_items WHERE key = $1",
    )
    .bind(&item.key)
    .fetch_optional(&mut **tx)
    .await?;
    let opt = |v: &Option<String>| {
        v.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
    };
    Ok(match existing {
        Some(old) => {
            let sec_name = match &item.secondary_name {
                Some(_) => opt(&item.secondary_name),
                None => old.secondary_name.clone(),
            };
            let sec_desc = match &item.secondary_description {
                Some(_) => opt(&item.secondary_description),
                None => old.secondary_description.clone(),
            };
            let primary_changed = old.name != item.name || old.description != item.description;
            let secondary_changed =
                old.secondary_name != sec_name || old.secondary_description != sec_desc;
            let has_secondary = sec_name.is_some() || sec_desc.is_some();
            let stale = if secondary_changed {
                false
            } else if primary_changed && has_secondary {
                true
            } else {
                old.translation_stale
            };
            (sec_name, sec_desc, stale)
        }
        None => (
            opt(&item.secondary_name),
            opt(&item.secondary_description),
            false,
        ),
    })
}

/// Creates a catalogue item, or replaces the one with the same key.
async fn put_item(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(item): Json<Item>,
) -> Result<Response> {
    caller.require_admin()?;
    let problems = form::check_definition(&item.form);
    if !problems.is_empty() {
        return invalid(
            problems
                .iter()
                .map(|(k, p)| format!("{k}: {p}"))
                .collect::<Vec<_>>()
                .join("; "),
        );
    }
    if item.key.trim().is_empty() || item.name.trim().is_empty() {
        return invalid("key and name are required");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let department = department_id(&mut tx, &item.department).await?;
    if let Some(key) = &item.workflow_key {
        let known: Option<i32> =
            sqlx::query_scalar("SELECT 1 FROM workflows WHERE key = $1 LIMIT 1")
                .bind(key)
                .fetch_optional(&mut *tx)
                .await?;
        if known.is_none() {
            return invalid(format!("no workflow '{key}'"));
        }
    }
    let (next_sec_name, next_sec_desc, next_stale) =
        resolve_catalogue_translation(&mut tx, &item).await?;
    sqlx::query(
        "INSERT INTO catalogue_items \
           (department_id, key, name, description, secondary_name, secondary_description, \
            translation_stale, kind, form, routing, workflow_key, priority, active) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13) \
         ON CONFLICT (tenant, key) DO UPDATE SET \
         department_id = $1, name = $3, description = $4, secondary_name = $5, \
         secondary_description = $6, translation_stale = $7, kind = $8, form = $9, \
         routing = $10, workflow_key = $11, priority = $12, active = $13",
    )
    .bind(department)
    .bind(&item.key)
    .bind(&item.name)
    .bind(&item.description)
    .bind(&next_sec_name)
    .bind(&next_sec_desc)
    .bind(next_stale)
    .bind(&item.kind)
    .bind(sqlx::types::Json(&item.form))
    .bind(sqlx::types::Json(&item.routing))
    .bind(&item.workflow_key)
    .bind(item.priority.as_str())
    .bind(item.active)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "catalogue.saved",
        &item.key,
        json!({"department": item.department, "active": item.active}),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({"key": item.key}))
}

/// Deletes an unused catalogue item. Restricted departments also require membership so callers
/// outside the department cannot probe whether restricted cases exist.
async fn remove_item(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(key): Path<String>,
) -> Result<Response> {
    caller.require_admin()?;
    let mut tx = db::begin_retention(&ctx.db, &caller.tenant).await?;
    let existing: Option<(uuid::Uuid, String, bool)> = sqlx::query_as(
        "SELECT c.id, d.key, d.restricted FROM catalogue_items c \
         JOIN departments d ON d.id = c.department_id WHERE c.key = $1 FOR UPDATE OF c",
    )
    .bind(&key)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((id, department, restricted)) = existing else {
        return Err(Error::NotFound);
    };
    if restricted && !caller.works_in(&department) {
        return crate::auth::forbidden(
            "only an administrator in a restricted department may delete its catalogue items",
        );
    }
    let deleted = sqlx::query("DELETE FROM catalogue_items WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await;
    match deleted {
        Ok(_) => {}
        Err(sqlx::Error::Database(db_err)) if db_err.code().as_deref() == Some("23503") => {
            return invalid(
                "this catalogue item is used by existing cases; mark it inactive instead",
            );
        }
        Err(err) => return Err(err.into()),
    }
    audit::record(
        &mut tx,
        &caller.sub,
        "catalogue.deleted",
        &key,
        json!({"department": department}),
    )
    .await?;
    tx.commit().await?;
    format::empty_json()
}

async fn policies(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    list(&ctx, &caller, "SELECT (to_jsonb(p) - 'tenant') || jsonb_build_object('department', d.key) FROM sla_policies p JOIN departments d ON d.id = p.department_id ORDER BY d.key, p.priority").await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    department: String,
    priority: Priority,
    response_minutes: u32,
    resolve_minutes: u32,
    #[serde(default = "eighty")]
    warn_percent: u8,
    calendar: Option<Calendar>,
}

fn eighty() -> u8 {
    80
}

async fn put_policy(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(p): Json<Policy>,
) -> Result<Response> {
    caller.require_admin()?;
    for minutes in [p.response_minutes, p.resolve_minutes] {
        if let Err(why) = sla::due(jiff::Timestamp::now(), minutes, p.calendar.as_ref()) {
            return invalid(why);
        }
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let department = department_id(&mut tx, &p.department).await?;
    sqlx::query(
        "INSERT INTO sla_policies (department_id, priority, response_minutes, resolve_minutes, warn_percent, calendar) \
         VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (tenant, department_id, priority) DO UPDATE SET \
         response_minutes = $3, resolve_minutes = $4, warn_percent = $5, calendar = $6",
    )
    .bind(department)
    .bind(p.priority.as_str())
    .bind(i32::try_from(p.response_minutes).unwrap_or(i32::MAX))
    .bind(i32::try_from(p.resolve_minutes).unwrap_or(i32::MAX))
    .bind(i32::from(p.warn_percent))
    .bind(p.calendar.as_ref().map(sqlx::types::Json))
    .execute(&mut *tx)
    .await?;
    audit::record(&mut tx, &caller.sub, "sla.saved", &p.department, json!({"priority": p.priority.as_str(), "response_minutes": p.response_minutes, "resolve_minutes": p.resolve_minutes})).await?;
    tx.commit().await?;
    format::empty_json()
}

async fn default_policies(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    list(
        &ctx,
        &caller,
        "SELECT to_jsonb(p) - 'tenant' FROM default_sla_policies p ORDER BY p.priority",
    )
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DefaultPolicyInput {
    priority: Priority,
    response_minutes: u32,
    resolve_minutes: u32,
    #[serde(default = "eighty")]
    warn_percent: u8,
    calendar: Option<Calendar>,
}

async fn put_default_policy(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(p): Json<DefaultPolicyInput>,
) -> Result<Response> {
    caller.require_admin()?;
    for minutes in [p.response_minutes, p.resolve_minutes] {
        if let Err(why) = sla::due(jiff::Timestamp::now(), minutes, p.calendar.as_ref()) {
            return invalid(why);
        }
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    sqlx::query(
        "INSERT INTO default_sla_policies (priority, response_minutes, resolve_minutes, warn_percent, calendar) \
         VALUES ($1, $2, $3, $4, $5) ON CONFLICT (tenant, priority) DO UPDATE SET \
         response_minutes = $2, resolve_minutes = $3, warn_percent = $4, calendar = $5",
    )
    .bind(p.priority.as_str())
    .bind(i32::try_from(p.response_minutes).unwrap_or(i32::MAX))
    .bind(i32::try_from(p.resolve_minutes).unwrap_or(i32::MAX))
    .bind(i32::from(p.warn_percent))
    .bind(p.calendar.as_ref().map(sqlx::types::Json))
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "sla.default_saved",
        p.priority.as_str(),
        json!({"priority": p.priority.as_str(), "response_minutes": p.response_minutes, "resolve_minutes": p.resolve_minutes}),
    )
    .await?;
    tx.commit().await?;
    format::empty_json()
}

async fn ola_policies(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    list(
        &ctx,
        &caller,
        "SELECT jsonb_build_object('department', d.key, 'priority', p.priority, \
           'target_minutes', p.target_minutes, 'calendar', p.calendar) \
         FROM ola_policies p JOIN departments d ON d.id = p.department_id \
         ORDER BY d.key, p.priority",
    )
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OlaPolicyInput {
    department: String,
    priority: Priority,
    target_minutes: u32,
    calendar: Option<Calendar>,
}

async fn put_ola_policy(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(p): Json<OlaPolicyInput>,
) -> Result<Response> {
    caller.require_admin()?;
    if p.target_minutes == 0 {
        return invalid("target_minutes must be positive");
    }
    if let Err(why) = sla::due(
        jiff::Timestamp::now(),
        p.target_minutes,
        p.calendar.as_ref(),
    ) {
        return invalid(why);
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let department = department_id(&mut tx, &p.department).await?;
    sqlx::query(
        "INSERT INTO ola_policies (department_id, priority, target_minutes, calendar) \
         VALUES ($1, $2, $3, $4) ON CONFLICT (tenant, department_id, priority) DO UPDATE SET \
         target_minutes = $3, calendar = $4",
    )
    .bind(department)
    .bind(p.priority.as_str())
    .bind(i32::try_from(p.target_minutes).unwrap_or(i32::MAX))
    .bind(p.calendar.as_ref().map(sqlx::types::Json))
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "ola.saved",
        &p.department,
        json!({"priority": p.priority.as_str(), "target_minutes": p.target_minutes}),
    )
    .await?;
    tx.commit().await?;
    format::empty_json()
}

#[derive(Deserialize)]
struct AssetFilter {
    limit: Option<u32>,
    #[serde(default)]
    offset: u32,
    #[serde(default)]
    all: bool,
    kind: Option<String>,
    site: Option<String>,
    maintenance: Option<bool>,
}

/// Active assets are visible to department staff and administrators; with `all`, administrators see retired ones too.
async fn assets(
    State(ctx): State<AppContext>,
    caller: Caller,
    Query(filter): Query<AssetFilter>,
) -> Result<Response> {
    if filter.all {
        caller.require_admin()?;
    } else if caller.departments.is_empty() && !caller.admin {
        return crate::auth::forbidden("staff only");
    }
    let (limit, offset) = super::Page {
        limit: filter.limit,
        offset: filter.offset,
    }
    .bounds(500)?;
    let kind = filter
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty());
    let site = filter
        .site
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty());
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(a) - 'tenant' FROM assets a \
         WHERE (NOT a.retired OR $1) \
           AND ($2::text IS NULL OR lower(a.kind) = lower($2)) \
           AND ($3::text IS NULL OR lower(COALESCE(a.site, '')) = lower($3)) \
           AND ($4::boolean IS NULL OR a.maintenance_mode = $4) \
         ORDER BY tag LIMIT $5 OFFSET $6",
    )
    .bind(filter.all)
    .bind(kind)
    .bind(site)
    .bind(filter.maintenance)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *tx)
    .await?;
    format::json(rows)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AssetInput {
    tag: String,
    name: String,
    kind: String,
    owner: Option<String>,
    #[serde(default)]
    site: Option<String>,
    #[serde(default)]
    building: Option<String>,
    #[serde(default)]
    maintenance_window: Option<String>,
    #[serde(default)]
    access_clearance: Option<String>,
    #[serde(default)]
    maintenance_mode: bool,
}

fn opt_text<'a>(value: Option<&'a str>, field: &str) -> Result<Option<&'a str>> {
    let trimmed = value.map(str::trim).filter(|v| !v.is_empty());
    if trimmed.is_some_and(|v| v.chars().count() > 200) {
        return invalid(format!("{field} is at most 200 characters"));
    }
    Ok(trimmed)
}

async fn add_asset(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(a): Json<AssetInput>,
) -> Result<Response> {
    caller.require_admin()?;
    let (tag, name, kind) = (a.tag.trim(), a.name.trim(), a.kind.trim());
    if tag.is_empty() || name.is_empty() || kind.is_empty() {
        return invalid("tag, name and kind are required");
    }
    let owner = opt_text(a.owner.as_deref(), "owner")?;
    let site = opt_text(a.site.as_deref(), "site")?;
    let building = opt_text(a.building.as_deref(), "building")?;
    let maintenance_window = opt_text(a.maintenance_window.as_deref(), "maintenance_window")?;
    let access_clearance = opt_text(a.access_clearance.as_deref(), "access_clearance")?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let id: Option<uuid::Uuid> = sqlx::query_scalar(
        "INSERT INTO assets (tag, name, kind, owner, site, building, maintenance_window, access_clearance, maintenance_mode) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
         ON CONFLICT (tenant, tag) DO NOTHING RETURNING id",
    )
    .bind(tag)
    .bind(name)
    .bind(kind)
    .bind(owner)
    .bind(site)
    .bind(building)
    .bind(maintenance_window)
    .bind(access_clearance)
    .bind(a.maintenance_mode)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(id) = id else {
        return invalid(format!("there is already an asset '{tag}'"));
    };
    audit::record(
        &mut tx,
        &caller.sub,
        "asset.created",
        &id.to_string(),
        json!({"tag": tag, "maintenance_mode": a.maintenance_mode}),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({"id": id}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AssetUpdate {
    tag: String,
    name: String,
    kind: String,
    owner: Option<String>,
    retired: Option<bool>,
    #[serde(default)]
    site: Option<String>,
    #[serde(default)]
    building: Option<String>,
    #[serde(default)]
    maintenance_window: Option<String>,
    #[serde(default)]
    access_clearance: Option<String>,
    #[serde(default)]
    maintenance_mode: Option<bool>,
}

#[derive(sqlx::FromRow)]
struct ExistingAsset {
    tag: String,
    name: String,
    kind: String,
    owner: Option<String>,
    retired: bool,
    site: Option<String>,
    building: Option<String>,
    maintenance_window: Option<String>,
    access_clearance: Option<String>,
    maintenance_mode: bool,
}

async fn edit_asset(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
    Json(a): Json<AssetUpdate>,
) -> Result<Response> {
    caller.require_admin()?;
    let id = parse_id(&id)?;
    let (tag, name, kind) = (a.tag.trim(), a.name.trim(), a.kind.trim());
    if tag.is_empty() || name.is_empty() || kind.is_empty() {
        return invalid("tag, name and kind are required");
    }
    let owner = opt_text(a.owner.as_deref(), "owner")?;
    let site = opt_text(a.site.as_deref(), "site")?;
    let building = opt_text(a.building.as_deref(), "building")?;
    let maintenance_window = opt_text(a.maintenance_window.as_deref(), "maintenance_window")?;
    let access_clearance = opt_text(a.access_clearance.as_deref(), "access_clearance")?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let existing: Option<ExistingAsset> = sqlx::query_as(
        "SELECT tag, name, kind, owner, retired, site, building, maintenance_window, access_clearance, maintenance_mode \
         FROM assets WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(old) = existing else {
        return Err(Error::NotFound);
    };
    let retired = a.retired.unwrap_or(old.retired);
    let maintenance_mode = a.maintenance_mode.unwrap_or(old.maintenance_mode);
    let unchanged = old.tag == tag
        && old.name == name
        && old.kind == kind
        && old.owner.as_deref() == owner
        && old.retired == retired
        && old.site.as_deref() == site
        && old.building.as_deref() == building
        && old.maintenance_window.as_deref() == maintenance_window
        && old.access_clearance.as_deref() == access_clearance
        && old.maintenance_mode == maintenance_mode;
    if !unchanged {
        let updated = sqlx::query(
            "UPDATE assets SET tag = $2, name = $3, kind = $4, owner = $5, retired = $6, \
               site = $7, building = $8, maintenance_window = $9, access_clearance = $10, \
               maintenance_mode = $11 \
             WHERE id = $1",
        )
        .bind(id)
        .bind(tag)
        .bind(name)
        .bind(kind)
        .bind(owner)
        .bind(retired)
        .bind(site)
        .bind(building)
        .bind(maintenance_window)
        .bind(access_clearance)
        .bind(maintenance_mode)
        .execute(&mut *tx)
        .await;
        match updated {
            Ok(_) => {}
            Err(sqlx::Error::Database(db_err)) if db_err.code().as_deref() == Some("23505") => {
                return invalid(format!("there is already an asset '{tag}'"));
            }
            Err(err) => return Err(err.into()),
        }
        let mut detail = json!({"tag": tag, "retired": retired});
        if maintenance_mode || maintenance_mode != old.maintenance_mode {
            detail["maintenance_mode"] = json!(maintenance_mode);
        }
        audit::record(
            &mut tx,
            &caller.sub,
            "asset.updated",
            &id.to_string(),
            detail,
        )
        .await?;
    }
    tx.commit().await?;
    format::empty_json()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AssetSyncInput {
    source: String,
    assets: Vec<AssetSyncItem>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AssetSyncItem {
    tag: String,
    name: String,
    kind: String,
    #[serde(default)]
    owner: Option<String>,
    #[serde(default)]
    site: Option<String>,
    #[serde(default)]
    building: Option<String>,
    #[serde(default)]
    maintenance_window: Option<String>,
    #[serde(default)]
    access_clearance: Option<String>,
    #[serde(default)]
    maintenance_mode: Option<bool>,
    #[serde(default)]
    retired: Option<bool>,
}

/// Creates or updates one synced asset; true when it was created. A descriptive field the source
/// leaves out keeps its value, and an empty one clears it.
async fn upsert_asset(tx: &mut db::Tx, item: &AssetSyncItem) -> Result<bool> {
    Ok(sqlx::query_scalar(
            "INSERT INTO assets (tag, name, kind, owner, site, building, maintenance_window, access_clearance, maintenance_mode, retired) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, COALESCE($9, false), COALESCE($10, false)) \
             ON CONFLICT (tenant, tag) DO UPDATE SET \
               name = EXCLUDED.name, \
               kind = EXCLUDED.kind, \
               owner = CASE WHEN $11 THEN EXCLUDED.owner ELSE assets.owner END, \
               site = CASE WHEN $12 THEN EXCLUDED.site ELSE assets.site END, \
               building = CASE WHEN $13 THEN EXCLUDED.building ELSE assets.building END, \
               maintenance_window = CASE WHEN $14 THEN EXCLUDED.maintenance_window \
                 ELSE assets.maintenance_window END, \
               access_clearance = CASE WHEN $15 THEN EXCLUDED.access_clearance \
                 ELSE assets.access_clearance END, \
               maintenance_mode = COALESCE($9, assets.maintenance_mode), \
               retired = COALESCE($10, assets.retired) \
             RETURNING (xmax = 0)",
        )
        .bind(item.tag.trim())
        .bind(item.name.trim())
        .bind(item.kind.trim())
        .bind(opt_text(item.owner.as_deref(), "owner")?)
        .bind(opt_text(item.site.as_deref(), "site")?)
        .bind(opt_text(item.building.as_deref(), "building")?)
        .bind(opt_text(item.maintenance_window.as_deref(), "maintenance_window")?)
        .bind(opt_text(item.access_clearance.as_deref(), "access_clearance")?)
        .bind(item.maintenance_mode)
        .bind(item.retired)
        .bind(item.owner.is_some())
        .bind(item.site.is_some())
        .bind(item.building.is_some())
        .bind(item.maintenance_window.is_some())
        .bind(item.access_clearance.is_some())
        .fetch_one(&mut **tx)
        .await?)
}

/// Idempotent inbound inventory sync for external MDM/RMM tools (Intune, Jamf, Fleet, etc.).
async fn sync_assets(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(input): Json<AssetSyncInput>,
) -> Result<Response> {
    if !caller.admin && !caller.service {
        return crate::auth::forbidden("administrators or sync services only");
    }
    let source = input.source.trim();
    if source.is_empty() || source.chars().count() > 100 {
        return invalid("source must be 1 to 100 characters");
    }
    if input.assets.is_empty() || input.assets.len() > 200 {
        return invalid("assets must contain 1 to 200 items");
    }
    let mut seen_tags = std::collections::HashSet::with_capacity(input.assets.len());
    for item in &input.assets {
        let (tag, name, kind) = (item.tag.trim(), item.name.trim(), item.kind.trim());
        if tag.is_empty() || name.is_empty() || kind.is_empty() {
            return invalid("every asset requires tag, name and kind");
        }
        if !seen_tags.insert(tag) {
            return invalid(format!("duplicate asset tag '{tag}' in sync batch"));
        }
        let _ = opt_text(item.owner.as_deref(), "owner")?;
        let _ = opt_text(item.site.as_deref(), "site")?;
        let _ = opt_text(item.building.as_deref(), "building")?;
        let _ = opt_text(item.maintenance_window.as_deref(), "maintenance_window")?;
        let _ = opt_text(item.access_clearance.as_deref(), "access_clearance")?;
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let mut created: usize = 0;
    let mut updated: usize = 0;
    for item in &input.assets {
        let inserted = upsert_asset(&mut tx, item).await?;
        if inserted {
            created += 1;
        } else {
            updated += 1;
        }
    }
    audit::record(
        &mut tx,
        &caller.sub,
        "assets.synced",
        source,
        json!({"created": created, "updated": updated}),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({"source": source, "created": created, "updated": updated}))
}

async fn asset_dependencies(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Response> {
    if caller.departments.is_empty() && !caller.admin {
        return crate::auth::forbidden("staff only");
    }
    let id = parse_id(&id)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let exists: Option<i32> = sqlx::query_scalar("SELECT 1 FROM assets WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    if exists.is_none() {
        return Err(Error::NotFound);
    }
    let depends_on: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id', a.id, 'tag', a.tag, 'name', a.name, 'kind', a.kind, 'relation', d.relation) \
         FROM asset_dependencies d JOIN assets a ON a.id = d.depends_on_id \
         WHERE d.asset_id = $1 ORDER BY a.tag",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    let depended_on_by: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id', a.id, 'tag', a.tag, 'name', a.name, 'kind', a.kind, 'relation', d.relation) \
         FROM asset_dependencies d JOIN assets a ON a.id = d.asset_id \
         WHERE d.depends_on_id = $1 ORDER BY a.tag",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    format::json(json!({"depends_on": depends_on, "depended_on_by": depended_on_by}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AssetDependencyInput {
    depends_on: uuid::Uuid,
    #[serde(default)]
    relation: Option<String>,
}

async fn add_asset_dependency(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
    Json(input): Json<AssetDependencyInput>,
) -> Result<Response> {
    caller.require_admin()?;
    let id = parse_id(&id)?;
    if id == input.depends_on {
        return invalid("an asset cannot depend on itself");
    }
    let relation = input.relation.as_deref().unwrap_or("depends_on");
    if !matches!(
        relation,
        "depends_on" | "hosted_on" | "powered_by" | "connected_to"
    ) {
        return invalid("relation must be depends_on, hosted_on, powered_by or connected_to");
    }
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let both_exist: i64 = sqlx::query_scalar("SELECT count(*) FROM assets WHERE id IN ($1, $2)")
        .bind(id)
        .bind(input.depends_on)
        .fetch_one(&mut *tx)
        .await?;
    if both_exist != 2 {
        return Err(Error::NotFound);
    }
    let cycle: bool = sqlx::query_scalar(
        "WITH RECURSIVE walk(node) AS ( \
           SELECT depends_on_id FROM asset_dependencies WHERE asset_id = $1 \
           UNION \
           SELECT d.depends_on_id FROM asset_dependencies d JOIN walk w ON d.asset_id = w.node \
         ) SELECT EXISTS(SELECT 1 FROM walk WHERE node = $2)",
    )
    .bind(input.depends_on)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if cycle {
        return invalid("dependency would create a cycle");
    }
    let added = sqlx::query(
        "INSERT INTO asset_dependencies (asset_id, depends_on_id, relation) VALUES ($1, $2, $3) \
         ON CONFLICT (tenant, asset_id, depends_on_id) DO NOTHING",
    )
    .bind(id)
    .bind(input.depends_on)
    .bind(relation)
    .execute(&mut *tx)
    .await?;
    if added.rows_affected() > 0 {
        audit::record(
            &mut tx,
            &caller.sub,
            "asset.dependency_added",
            &id.to_string(),
            json!({"depends_on": input.depends_on, "relation": relation}),
        )
        .await?;
    }
    tx.commit().await?;
    format::empty_json()
}

async fn remove_asset_dependency(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path((id, target)): Path<(String, String)>,
) -> Result<Response> {
    caller.require_admin()?;
    let id = parse_id(&id)?;
    let target = parse_id(&target)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let deleted =
        sqlx::query("DELETE FROM asset_dependencies WHERE asset_id = $1 AND depends_on_id = $2")
            .bind(id)
            .bind(target)
            .execute(&mut *tx)
            .await?;
    if deleted.rows_affected() == 0 {
        return Err(Error::NotFound);
    }
    audit::record(
        &mut tx,
        &caller.sub,
        "asset.dependency_removed",
        &id.to_string(),
        json!({"depends_on": target}),
    )
    .await?;
    tx.commit().await?;
    format::empty_json()
}

/// Visible cases attached to an asset, using the same visibility and subject-masking rules as the case list.
async fn asset_cases(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
    Query(page): Query<super::Page>,
) -> Result<Response> {
    if caller.departments.is_empty() && !caller.admin {
        return crate::auth::forbidden("staff only");
    }
    let id = parse_id(&id)?;
    let (limit, offset) = page.bounds(200)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let exists: Option<i32> = sqlx::query_scalar("SELECT 1 FROM assets WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    if exists.is_none() {
        return Err(Error::NotFound);
    }
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id', c.id, 'number', c.number, 'kind', c.kind, 'status', c.status, \
           'priority', c.priority, 'queue', c.queue, 'department', d.key, 'assignee', c.assignee, \
           'created_at', c.created_at, 'response_due', c.response_due, 'resolve_due', c.resolve_due, \
           'subject', CASE WHEN d.restricted AND c.requester <> $2 AND NOT $3::jsonb ? d.key THEN i.name ELSE c.subject END) \
         FROM case_assets ca JOIN cases c ON c.id = ca.case_id \
         JOIN departments d ON d.id = c.department_id JOIN catalogue_items i ON i.id = c.catalogue_item_id \
         WHERE ca.asset_id = $1 \
           AND (c.requester = $2 OR $3::jsonb ? d.key OR ($4 AND NOT d.restricted) OR EXISTS (SELECT 1 FROM tasks t \
             JOIN departments td ON td.id = t.department_id WHERE t.case_id = c.id AND $3::jsonb ? td.key)) \
         ORDER BY array_position(ARRAY['urgent','high','normal','low'], c.priority), c.resolve_due NULLS LAST, c.number \
         LIMIT $5 OFFSET $6",
    )
    .bind(id)
    .bind(&caller.sub)
    .bind(caller.departments_json())
    .bind(caller.admin)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *tx)
    .await?;
    format::json(rows)
}

/// Active provisioned users for assignee suggestions (names only, no email addresses).
async fn users(
    State(ctx): State<AppContext>,
    caller: Caller,
    Query(page): Query<super::Page>,
) -> Result<Response> {
    if caller.departments.is_empty() && !caller.admin {
        return crate::auth::forbidden("staff only");
    }
    let (limit, offset) = page.bounds(500)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('user_name', u.user_name, 'display_name', u.display_name) \
         FROM users u WHERE u.active ORDER BY u.display_name, u.user_name LIMIT $1 OFFSET $2",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *tx)
    .await?;
    format::json(rows)
}

async fn webhooks(State(ctx): State<AppContext>, caller: Caller) -> Result<Response> {
    caller.require_admin()?;
    list(
        &ctx,
        &caller,
        "SELECT to_jsonb(w) - 'tenant' - 'secret' FROM webhooks w ORDER BY url",
    )
    .await
}

/// The events a webhook may ask for.
const EVENTS: [&str; 6] = [
    "case.created",
    "case.status_changed",
    "case.satisfaction.low",
    "task.completed",
    "sla.escalated",
    "approval.decided",
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WebhookInput {
    url: String,
    events: Vec<String>,
}

fn validate_webhook(ctx: &AppContext, hook: WebhookInput) -> Result<(String, Vec<String>)> {
    let url = hook.url.trim().to_owned();
    if !(url.starts_with("https://")
        || (!ctx.environment.is_production_like() && url.starts_with("http://")))
    {
        return invalid("the url must be https");
    }
    if hook.events.is_empty() || hook.events.iter().any(|e| !EVENTS.contains(&e.as_str())) {
        return invalid(format!("events must be from: {}", EVENTS.join(", ")));
    }
    let mut events = Vec::with_capacity(hook.events.len());
    for event in hook.events {
        if !events.contains(&event) {
            events.push(event);
        }
    }
    Ok((url, events))
}

/// The signing secret is returned once.
async fn add_webhook(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(hook): Json<WebhookInput>,
) -> Result<Response> {
    caller.require_admin()?;
    let (url, events) = validate_webhook(&ctx, hook)?;
    let mut key = [0_u8; 32];
    getrandom::fill(&mut key).map_err(|e| Error::string(&e.to_string()))?;
    let secret = format!(
        "whsec_{}",
        base64::engine::general_purpose::STANDARD.encode(key)
    );
    let stored_secret = crate::secrets::seal(&secret, &format!("{}:webhook", caller.tenant))?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO webhooks (url, secret, events) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(&url)
    .bind(&stored_secret)
    .bind(Value::from(events.clone()))
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "webhook.created",
        &id.to_string(),
        json!({"events": events}),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({"id": id, "secret": secret}))
}

/// Updates URL and subscribed events while keeping the existing signing secret.
async fn edit_webhook(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
    Json(hook): Json<WebhookInput>,
) -> Result<Response> {
    caller.require_admin()?;
    let id = parse_id(&id)?;
    let (url, events) = validate_webhook(&ctx, hook)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let existing: Option<(String, Value)> =
        sqlx::query_as("SELECT url, events FROM webhooks WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some((old_url, old_events)) = existing else {
        return Err(Error::NotFound);
    };
    let new_events = Value::from(events.clone());
    if old_url != url || old_events != new_events {
        sqlx::query("UPDATE webhooks SET url = $2, events = $3 WHERE id = $1")
            .bind(id)
            .bind(&url)
            .bind(&new_events)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "DELETE FROM outbox WHERE webhook_id = $1 AND delivered_at IS NULL \
             AND NOT ($2::jsonb ? kind)",
        )
        .bind(id)
        .bind(&new_events)
        .execute(&mut *tx)
        .await?;
        audit::record(
            &mut tx,
            &caller.sub,
            "webhook.updated",
            &id.to_string(),
            json!({"events": events}),
        )
        .await?;
    }
    tx.commit().await?;
    format::empty_json()
}

/// Stops deliveries to a webhook, including those still waiting.
async fn remove_webhook(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Response> {
    caller.require_admin()?;
    let id = parse_id(&id)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let removed = sqlx::query("DELETE FROM webhooks WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if removed.rows_affected() == 0 {
        return Err(Error::NotFound);
    }
    audit::record(
        &mut tx,
        &caller.sub,
        "webhook.removed",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    format::empty_json()
}
