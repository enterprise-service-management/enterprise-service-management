//! Case links and asset attachments (§6.7). Serialize with legal holds and erasure.

use axa::prelude::*;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::{Access, Caller, audit, db, forbidden, invalid, load, parse_id};

pub(super) fn may_link(from: Access, to: Access) -> bool {
    from == Access::Agent && to != Access::Tasks
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Link {
    to: Uuid,
    relation: String,
}

pub(super) async fn link(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
    Json(new): Json<Link>,
) -> Result<Response> {
    change_link(&ctx, &caller, parse_id(&case)?, new, Edit::Add).await
}

pub(super) async fn unlink(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path((case, to, relation)): Path<(String, String, String)>,
) -> Result<Response> {
    caller.require_admin()?;
    let link = Link {
        to: parse_id(&to)?,
        relation,
    };
    change_link(&ctx, &caller, parse_id(&case)?, link, Edit::Remove).await
}

enum Edit {
    Add,
    Remove,
}

async fn change_link(
    ctx: &AppContext,
    caller: &Caller,
    case: Uuid,
    link: Link,
    edit: Edit,
) -> Result<Response> {
    let mut tx = db::begin_retention(&ctx.db, &caller.tenant).await?;
    let (origin, from) = load(&mut tx, caller, case, false).await?;
    let (target, to) = load(&mut tx, caller, link.to, false).await?;
    if !may_link(from, to) {
        return forbidden(
            "only the owning department with access to the other case may change links",
        );
    }
    if !["relates_to", "caused_by", "duplicate_of", "resolved_by"].contains(&link.relation.as_str())
        || link.to == case
    {
        return invalid("not a valid link");
    }
    // Fail closed even during a rollout before the deletion triggers are installed.
    if matches!(edit, Edit::Remove)
        && (origin["legal_hold"] != false || target["legal_hold"] != false)
    {
        return invalid("this link is missing or protected");
    }
    let (statement, action) = match edit {
        Edit::Add => (
            "INSERT INTO case_links (from_case, to_case, relation) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
            "case.linked",
        ),
        Edit::Remove => (
            "DELETE FROM case_links WHERE from_case = $1 AND to_case = $2 AND relation = $3",
            "case.unlinked",
        ),
    };
    let changed = sqlx::query(statement)
        .bind(case)
        .bind(link.to)
        .bind(&link.relation)
        .execute(&mut *tx)
        .await?;
    if changed.rows_affected() > 0 {
        audit::record(
            &mut tx,
            &caller.sub,
            action,
            &case.to_string(),
            json!({"to": link.to, "relation": link.relation}),
        )
        .await?;
    } else if matches!(edit, Edit::Remove) {
        return invalid("this link is missing or protected");
    }
    tx.commit().await?;
    format::empty_json()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AssetTag {
    tag: String,
}

pub(super) async fn attach_asset(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
    Json(new): Json<AssetTag>,
) -> Result<Response> {
    change_asset(&ctx, &caller, parse_id(&case)?, AssetEdit::Attach(new.tag)).await
}

pub(super) async fn detach_asset(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path((case, asset)): Path<(String, String)>,
) -> Result<Response> {
    caller.require_admin()?;
    change_asset(
        &ctx,
        &caller,
        parse_id(&case)?,
        AssetEdit::Detach(parse_id(&asset)?),
    )
    .await
}

enum AssetEdit {
    Attach(String),
    Detach(Uuid),
}

async fn change_asset(
    ctx: &AppContext,
    caller: &Caller,
    case: Uuid,
    edit: AssetEdit,
) -> Result<Response> {
    let mut tx = db::begin_retention(&ctx.db, &caller.tenant).await?;
    let (found, access) = load(&mut tx, caller, case, false).await?;
    if access != Access::Agent {
        return forbidden("only the owning department may change attached assets");
    }
    let (asset, action) = match edit {
        AssetEdit::Attach(tag) => {
            let asset: Option<(Uuid, bool)> =
                sqlx::query_as("SELECT id, retired FROM assets WHERE tag = $1")
                    .bind(&tag)
                    .fetch_optional(&mut *tx)
                    .await?;
            let Some((asset, retired)) = asset else {
                return invalid(format!("no asset '{tag}'"));
            };
            if retired {
                return invalid(format!("asset '{tag}' is retired"));
            }
            let added = sqlx::query("INSERT INTO case_assets (case_id, asset_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
                .bind(case).bind(asset).execute(&mut *tx).await?;
            if added.rows_affected() == 0 {
                return format::empty_json();
            }
            (asset, "case.asset_added")
        }
        AssetEdit::Detach(asset) => {
            if found["legal_hold"] != false {
                return invalid("this attachment is missing or protected");
            }
            let removed =
                sqlx::query("DELETE FROM case_assets WHERE case_id = $1 AND asset_id = $2")
                    .bind(case)
                    .bind(asset)
                    .execute(&mut *tx)
                    .await?;
            if removed.rows_affected() == 0 {
                return invalid("this attachment is missing or protected");
            }
            (asset, "case.asset_removed")
        }
    };
    audit::record(
        &mut tx,
        &caller.sub,
        action,
        &case.to_string(),
        json!({"asset_id":asset}),
    )
    .await?;
    tx.commit().await?;
    format::empty_json()
}
