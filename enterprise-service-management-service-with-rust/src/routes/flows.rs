//! Guided troubleshooting / interactive decision-tree self-service flows (spec §6.8, §9).

use std::collections::{BTreeMap, BTreeSet};

use axa::prelude::*;
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{id as parse_id, invalid};
use crate::{
    audit,
    auth::{Caller, forbidden},
    db,
};

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/api")
        .add("/flows", get(list).post(save))
        .add("/flows/{id}", delete(remove))
}

#[derive(Deserialize)]
struct ListQuery {
    #[serde(default)]
    all: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FlowOption {
    label: String,
    next: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FlowNode {
    id: String,
    prompt: String,
    #[serde(default)]
    options: Vec<FlowOption>,
    #[serde(default)]
    resolution: Option<String>,
    #[serde(default)]
    catalogue_key: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FlowInput {
    key: String,
    title: String,
    #[serde(default)]
    description: String,
    department: String,
    #[serde(default)]
    fallback_catalogue_key: Option<String>,
    start_node: String,
    nodes: Vec<FlowNode>,
    #[serde(default = "yes")]
    published: bool,
}

fn yes() -> bool {
    true
}

fn valid_slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Validates that the decision tree has unique non-empty node ids, a valid `start_node`,
/// valid target links, no cycles, and a resolution or catalogue link on every leaf.
fn validate_tree(start_node: &str, nodes: &[FlowNode]) -> std::result::Result<(), String> {
    if nodes.is_empty() {
        return Err("nodes must not be empty".to_owned());
    }
    let mut index: BTreeMap<&str, &FlowNode> = BTreeMap::new();
    for node in nodes {
        let id = node.id.trim();
        if id.is_empty() || node.prompt.trim().is_empty() {
            return Err("every node requires a non-empty id and prompt".to_owned());
        }
        if index.insert(id, node).is_some() {
            return Err(format!("duplicate node id '{id}'"));
        }
        if node.options.is_empty()
            && node
                .resolution
                .as_deref()
                .is_none_or(|r| r.trim().is_empty())
            && node
                .catalogue_key
                .as_deref()
                .is_none_or(|k| k.trim().is_empty())
        {
            return Err(format!(
                "leaf node '{id}' must specify resolution or catalogue_key"
            ));
        }
    }
    if !index.contains_key(start_node) {
        return Err(format!("start_node '{start_node}' does not exist"));
    }
    for node in nodes {
        for opt in &node.options {
            if opt.label.trim().is_empty() {
                return Err(format!("node '{}' has an empty option label", node.id));
            }
            if !index.contains_key(opt.next.as_str()) {
                return Err(format!(
                    "node '{}' points to unknown next node '{}'",
                    node.id, opt.next
                ));
            }
        }
    }
    // DFS cycle check across all nodes so flows always terminate.
    let mut visiting = BTreeSet::new();
    let mut visited = BTreeSet::new();
    for &id in index.keys() {
        if has_cycle(id, &index, &mut visiting, &mut visited) {
            return Err("guided flow must be acyclic".to_owned());
        }
    }
    Ok(())
}

fn has_cycle<'a>(
    node_id: &'a str,
    index: &BTreeMap<&'a str, &'a FlowNode>,
    visiting: &mut BTreeSet<&'a str>,
    visited: &mut BTreeSet<&'a str>,
) -> bool {
    if visited.contains(node_id) {
        return false;
    }
    if !visiting.insert(node_id) {
        return true;
    }
    if let Some(node) = index.get(node_id) {
        for opt in &node.options {
            if has_cycle(opt.next.as_str(), index, visiting, visited) {
                return true;
            }
        }
    }
    visiting.remove(node_id);
    visited.insert(node_id);
    false
}

async fn list(
    State(ctx): State<AppContext>,
    caller: Caller,
    Query(query): Query<ListQuery>,
) -> Result<Response> {
    let is_staff = caller.admin || !caller.departments.is_empty();
    let include_all = query.all && is_staff;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let items: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object(
            'id', f.id,
            'key', f.key,
            'title', f.title,
            'description', f.description,
            'department', d.key,
            'department_name', d.name,
            'fallback_catalogue_key', f.fallback_catalogue_key,
            'start_node', f.start_node,
            'nodes', f.nodes,
            'published', f.published,
            'created_at', f.created_at
         ) FROM guided_flows f
         JOIN departments d ON d.id = f.department_id
         WHERE $1 OR f.published
         ORDER BY f.title, f.key",
    )
    .bind(include_all)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    format::json(json!({"items": items}))
}

async fn save(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(input): Json<FlowInput>,
) -> Result<Response> {
    if !caller.admin && !caller.works_in(&input.department) {
        return forbidden("only department staff or administrators may manage guided flows");
    }
    if !valid_slug(&input.key) {
        return invalid(
            "key must be lowercase letters, digits, hyphens or underscores (1–64 chars)",
        );
    }
    if input.title.trim().is_empty() {
        return invalid("title is required");
    }
    if let Err(why) = validate_tree(&input.start_node, &input.nodes) {
        return invalid(why);
    }

    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let dept_id: Option<uuid::Uuid> =
        sqlx::query_scalar("SELECT id FROM departments WHERE key = $1")
            .bind(&input.department)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(dept_id) = dept_id else {
        return invalid(format!("no department '{}'", input.department));
    };

    let nodes_json = serde_json::to_value(&input.nodes)?;
    let id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO guided_flows \
         (key, title, description, department_id, fallback_catalogue_key, start_node, nodes, published) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
         ON CONFLICT (tenant, key) DO UPDATE SET \
            title = EXCLUDED.title, \
            description = EXCLUDED.description, \
            department_id = EXCLUDED.department_id, \
            fallback_catalogue_key = EXCLUDED.fallback_catalogue_key, \
            start_node = EXCLUDED.start_node, \
            nodes = EXCLUDED.nodes, \
            published = EXCLUDED.published \
         RETURNING id",
    )
    .bind(&input.key)
    .bind(input.title.trim())
    .bind(input.description.trim())
    .bind(dept_id)
    .bind(
        input
            .fallback_catalogue_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
    )
    .bind(input.start_node.trim())
    .bind(nodes_json)
    .bind(input.published)
    .fetch_one(&mut *tx)
    .await?;

    audit::record(
        &mut tx,
        &caller.sub,
        "flow.saved",
        &id.to_string(),
        json!({"key": input.key, "department": input.department, "published": input.published}),
    )
    .await?;
    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(json!({"id": id, "key": input.key})),
    )
        .into_response())
}

async fn remove(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Response> {
    caller.require_admin()?;
    let id = parse_id(&id)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let key: Option<String> =
        sqlx::query_scalar("DELETE FROM guided_flows WHERE id = $1 RETURNING key")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(key) = key else {
        return Err(Error::NotFound);
    };
    audit::record(
        &mut tx,
        &caller.sub,
        "flow.deleted",
        &id.to_string(),
        json!({"key": key}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decision_tree_validation_accepts_dag_and_refuses_cycles() {
        let valid = vec![
            FlowNode {
                id: "start".into(),
                prompt: "Is Wi-Fi turned on?".into(),
                options: vec![
                    FlowOption {
                        label: "Yes".into(),
                        next: "escalate".into(),
                    },
                    FlowOption {
                        label: "No".into(),
                        next: "fix".into(),
                    },
                ],
                resolution: None,
                catalogue_key: None,
            },
            FlowNode {
                id: "fix".into(),
                prompt: "Turn Wi-Fi back on".into(),
                options: vec![],
                resolution: Some("Toggle Wi-Fi in Settings.".into()),
                catalogue_key: None,
            },
            FlowNode {
                id: "escalate".into(),
                prompt: "Raise an IT request".into(),
                options: vec![],
                resolution: None,
                catalogue_key: Some("it-help".into()),
            },
        ];
        assert!(validate_tree("start", &valid).is_ok());

        let cyclic = vec![
            FlowNode {
                id: "a".into(),
                prompt: "Step A".into(),
                options: vec![FlowOption {
                    label: "Go B".into(),
                    next: "b".into(),
                }],
                resolution: None,
                catalogue_key: None,
            },
            FlowNode {
                id: "b".into(),
                prompt: "Step B".into(),
                options: vec![FlowOption {
                    label: "Loop A".into(),
                    next: "a".into(),
                }],
                resolution: None,
                catalogue_key: None,
            },
        ];
        assert!(validate_tree("a", &cyclic).is_err());
    }
}
