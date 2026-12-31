//! Built-in department starter packs (ESM core & public-sector templates).

use axa::prelude::*;
use enterprise_service_management_domain::packs;
use serde_json::{Value, json};

use crate::{audit, auth::Caller, db};

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/api")
        .add("/starter-packs", get(list))
        .add("/starter-packs/{key}/apply", post(apply))
}

async fn list(_ctx: State<AppContext>, caller: Caller) -> Result<Response> {
    caller.require_admin()?;
    let summary: Vec<Value> = packs::all()
        .into_iter()
        .map(|p| {
            json!({
                "key": p.key,
                "name": p.name,
                "description": p.description,
                "department": p.department,
                "restricted": p.restricted,
                "catalogue_keys": p.catalogue.iter().map(|c| c.key).collect::<Vec<_>>(),
                "workflow_keys": p.workflows.iter().map(|w| w.key).collect::<Vec<_>>(),
            })
        })
        .collect();
    format::json(summary)
}

async fn add_targets(tx: &mut db::Tx, policies: &[packs::PackSla]) -> Result<()> {
    for policy in policies {
        let dept_id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM departments WHERE key = $1")
            .bind(policy.department)
            .fetch_one(&mut **tx)
            .await?;
        sqlx::query(
            "INSERT INTO sla_policies \
               (department_id, priority, response_minutes, resolve_minutes, warn_percent, calendar) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT (tenant, department_id, priority) DO NOTHING",
        )
        .bind(dept_id)
        .bind(policy.priority.as_str())
        .bind(policy.response_minutes)
        .bind(policy.resolve_minutes)
        .bind(policy.warn_percent)
        .bind(policy.calendar.as_ref().map(serde_json::to_value).transpose()?)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

async fn apply(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(key): Path<String>,
) -> Result<Response> {
    caller.require_admin()?;
    let Some(pack) = packs::find(&key) else {
        return Err(Error::NotFound);
    };
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    // A pack may be the first thing a new tenant does.
    sqlx::query("INSERT INTO tenants (id) VALUES ($1) ON CONFLICT DO NOTHING")
        .bind(&caller.tenant)
        .execute(&mut *tx)
        .await?;

    let mut departments_created = 0_u64;
    for dept in &pack.departments {
        let done = sqlx::query(
            "INSERT INTO departments (key, name, restricted) VALUES ($1, $2, $3) \
             ON CONFLICT (tenant, key) DO NOTHING",
        )
        .bind(dept.key)
        .bind(dept.name)
        .bind(dept.restricted)
        .execute(&mut *tx)
        .await?;
        departments_created += done.rows_affected();
    }

    let mut workflows_created = 0_u64;
    for wf in &pack.workflows {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM workflows WHERE key = $1)")
                .bind(wf.key)
                .fetch_one(&mut *tx)
                .await?;
        if !exists {
            sqlx::query("INSERT INTO workflows (key, name, version, steps) VALUES ($1, $2, 1, $3)")
                .bind(wf.key)
                .bind(wf.name)
                .bind(serde_json::to_value(&wf.steps)?)
                .execute(&mut *tx)
                .await?;
            workflows_created += 1;
        }
    }

    let mut catalogue_created = 0_u64;
    for item in &pack.catalogue {
        let dept_id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM departments WHERE key = $1")
            .bind(item.department)
            .fetch_one(&mut *tx)
            .await?;
        let done = sqlx::query(
            "INSERT INTO catalogue_items \
               (key, name, department_id, description, kind, form, routing, workflow_key, priority, active) \
             VALUES ($1, $2, $3, $4, $5, $6, '[]'::jsonb, $7, $8, true) \
             ON CONFLICT (tenant, key) DO NOTHING",
        )
        .bind(item.key)
        .bind(item.name)
        .bind(dept_id)
        .bind(item.description)
        .bind(item.kind)
        .bind(serde_json::to_value(&item.form)?)
        .bind(item.workflow_key)
        .bind(item.priority.as_str())
        .execute(&mut *tx)
        .await?;
        catalogue_created += done.rows_affected();
    }

    add_targets(&mut tx, &pack.sla_policies).await?;

    audit::record(
        &mut tx,
        &caller.sub,
        "starter_pack.applied",
        pack.key,
        json!({
            "departments_created": departments_created,
            "workflows_created": workflows_created,
            "catalogue_created": catalogue_created,
        }),
    )
    .await?;
    tx.commit().await?;
    format::json(json!({
        "key": pack.key,
        "departments_created": departments_created,
        "workflows_created": workflows_created,
        "catalogue_created": catalogue_created,
    }))
}
