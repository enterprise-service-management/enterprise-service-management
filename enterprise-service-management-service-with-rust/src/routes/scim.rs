//! The part of SCIM 2.0 (RFC 7644) an identity provider needs to keep its users here: create,
//! change, replace, list and deactivate (spec §7.3). What a caller may do comes from their token.

use axa::prelude::*;
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{id as parse_id, invalid};
use crate::{audit, auth::Caller, db};

pub(super) fn routes() -> Routes {
    Routes::new()
        .prefix("/scim/v2")
        .add("/Users", get(list).post(add))
        .add(
            "/Users/{id}",
            get(show).put(replace).patch(patch).delete(deactivate),
        )
}

const USER_SCHEMA: &str = "urn:ietf:params:scim:schemas:core:2.0:User";
// Lower case: attribute names are compared without case.
const CORE_PREFIX: &str = "urn:ietf:params:scim:schemas:core:2.0:user:";
const ENTERPRISE: &str = "urn:ietf:params:scim:schemas:extension:enterprise:2.0:user";
/// The most users one page of the list holds.
const PAGE: i64 = 500;

fn resource(row: &Value) -> Value {
    let emails = match row["email"].as_str() {
        Some(e) => json!([{"value": e, "primary": true}]),
        None => json!([]),
    };
    json!({
        "schemas": [USER_SCHEMA],
        "id": row["id"],
        "userName": row["user_name"],
        "externalId": row["external_id"],
        "displayName": row["display_name"],
        "emails": emails,
        "active": row["active"],
        "preferredLanguage": row["preferred_language"],
        "languages": row["languages"],
        "department": row["department"],
        "location": row["location"],
        "manager": row["manager"],
    })
}

/// The attributes kept of a user, as the `users` table holds them.
#[derive(Clone, Default, PartialEq, Deserialize)]
struct Person {
    user_name: String,
    external_id: Option<String>,
    display_name: String,
    email: Option<String>,
    active: bool,
    preferred_language: String,
    languages: Vec<String>,
    department: Option<String>,
    location: Option<String>,
    manager: Option<String>,
}

fn refused(why: &str) -> Error {
    Error::CustomError(
        StatusCode::UNPROCESSABLE_ENTITY,
        axa::error::ErrorDetail::new("invalid", why),
    )
}

/// A string attribute, trimmed; blank is no value.
fn text(value: Option<&Value>) -> Result<Option<String>> {
    let Some(value) = value else { return Ok(None) };
    let value = value
        .as_str()
        .ok_or_else(|| refused("a text attribute must be a string"))?
        .trim();
    Ok((!value.is_empty()).then(|| value.to_owned()))
}

/// A boolean, which some providers send as `"True"` or `"False"`.
fn flag(value: &Value) -> Option<bool> {
    value
        .as_bool()
        .or_else(|| value.as_str()?.to_ascii_lowercase().parse().ok())
}

/// The one address kept: the primary one, else the work one, else the first.
fn chosen_email(value: &Value) -> Result<Option<String>> {
    let all = value
        .as_array()
        .ok_or_else(|| refused("emails must be a list"))?;
    let chosen = all
        .iter()
        .find(|e| flag(&e["primary"]) == Some(true))
        .or_else(|| all.iter().find(|e| e["type"] == "work"))
        .or_else(|| all.first());
    text(chosen.map(|e| &e["value"]))
}

/// A manager, sent as an id, as `{"value": id}` or as a list of those.
fn reference(value: Option<&Value>) -> Result<Option<String>> {
    match value {
        Some(Value::Array(all)) => reference(all.first()),
        Some(Value::Object(one)) => text(one.get("value")),
        other => text(other),
    }
}

fn language(code: &str) -> Result<String> {
    let c = code.trim().to_ascii_lowercase();
    if (2..=5).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') {
        Ok(c)
    } else {
        Err(refused("invalid language code"))
    }
}

fn languages(value: Option<&Value>) -> Result<Vec<String>> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    value
        .as_array()
        .ok_or_else(|| refused("languages must be a list"))?
        .iter()
        .map(|code| language(code.as_str().unwrap_or_default()))
        .collect()
}

impl Person {
    /// Applies one attribute; no value removes it. Attributes not kept here are ignored.
    fn set(&mut self, attribute: &str, value: Option<&Value>) -> Result<()> {
        let value = value.filter(|v| !v.is_null());
        let lower = attribute.to_ascii_lowercase();
        let name = lower.strip_prefix(CORE_PREFIX).unwrap_or(&lower);
        if name == ENTERPRISE {
            return self.set_extension(value);
        }
        let name = name
            .strip_prefix(ENTERPRISE)
            .and_then(|rest| rest.strip_prefix(':'))
            .unwrap_or(name);
        match name {
            "username" => {
                self.user_name = text(value)?.ok_or_else(|| refused("userName is required"))?;
            }
            "externalid" => self.external_id = text(value)?,
            "displayname" => self.display_name = text(value)?.unwrap_or_default(),
            "emails" => self.email = value.map(chosen_email).transpose()?.flatten(),
            "emails.value" | "emails[type eq \"work\"].value" | "emails[primary eq true].value" => {
                self.email = text(value)?;
            }
            "active" => {
                self.active = value
                    .and_then(flag)
                    .ok_or_else(|| refused("active must be true or false"))?;
            }
            "preferredlanguage" => {
                self.preferred_language = text(value)?
                    .map(|code| language(&code))
                    .transpose()?
                    .unwrap_or_default();
            }
            "languages" => self.languages = languages(value)?,
            "department" => self.department = text(value)?,
            "location" => self.location = text(value)?,
            "manager" | "manager.value" => self.manager = reference(value)?,
            _ => {}
        }
        Ok(())
    }

    /// The enterprise extension given whole.
    fn set_extension(&mut self, value: Option<&Value>) -> Result<()> {
        let Some(value) = value else {
            (self.department, self.manager) = (None, None);
            return Ok(());
        };
        let attributes = value
            .as_object()
            .ok_or_else(|| refused("an extension must be an object"))?;
        for (name, value) in attributes {
            self.set(name, Some(value))?;
        }
        Ok(())
    }

    /// A whole resource, as sent to create or replace a user.
    fn from_resource(resource: &Map<String, Value>, active: bool) -> Result<Self> {
        let mut person = Self {
            active,
            ..Self::default()
        };
        // Extensions last, so that they win over a top-level spelling.
        for extension in [false, true] {
            for (name, value) in resource {
                if name.starts_with("urn:") == extension && !value.is_null() {
                    person.set(name, Some(value))?;
                }
            }
        }
        person.complete()
    }

    /// Fills the defaults and refuses a user with no name.
    fn complete(mut self) -> Result<Self> {
        if self.user_name.is_empty() {
            return Err(refused("userName is required"));
        }
        if self.preferred_language.is_empty() {
            "en".clone_into(&mut self.preferred_language);
        }
        if self.languages.is_empty() {
            self.languages = vec![self.preferred_language.clone()];
        }
        Ok(self)
    }

    /// The names of the attributes, `active` aside, that differ; names only, for the audit log.
    fn changed_from(&self, before: &Self) -> Vec<&'static str> {
        [
            ("userName", self.user_name != before.user_name),
            ("externalId", self.external_id != before.external_id),
            ("displayName", self.display_name != before.display_name),
            ("emails", self.email != before.email),
            (
                "preferredLanguage",
                self.preferred_language != before.preferred_language,
            ),
            ("languages", self.languages != before.languages),
            ("department", self.department != before.department),
            ("location", self.location != before.location),
            ("manager", self.manager != before.manager),
        ]
        .into_iter()
        .filter_map(|(name, changed)| changed.then_some(name))
        .collect()
    }
}

async fn find(tx: &mut db::Tx, id: uuid::Uuid) -> Result<Value> {
    let row: Option<Value> = sqlx::query_scalar("SELECT to_jsonb(u) FROM users u WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
    row.ok_or(Error::NotFound)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Search {
    filter: Option<String>,
    start_index: Option<i64>,
    count: Option<i64>,
}

/// Supports the one filter providers use to find a user: `userName eq "…"`.
async fn list(
    State(ctx): State<AppContext>,
    caller: Caller,
    Query(search): Query<Search>,
) -> Result<Response> {
    caller.require_admin()?;
    let name = match &search.filter {
        None => None,
        Some(f) => match f
            .strip_prefix("userName eq \"")
            .and_then(|r| r.strip_suffix('"'))
        {
            Some(n) => Some(n.to_string()),
            None => return invalid("only 'userName eq \"…\"' is supported"),
        },
    };
    let start = search.start_index.unwrap_or(1).max(1);
    let count = search.count.unwrap_or(PAGE).clamp(0, PAGE);
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let total: i64 =
        sqlx::query_scalar("SELECT count(*) FROM users WHERE $1::text IS NULL OR user_name = $1")
            .bind(&name)
            .fetch_one(&mut *tx)
            .await?;
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(u) FROM users u WHERE $1::text IS NULL OR user_name = $1 \
         ORDER BY user_name LIMIT $2 OFFSET $3",
    )
    .bind(&name)
    .bind(count)
    .bind(start - 1)
    .fetch_all(&mut *tx)
    .await?;
    let resources: Vec<Value> = rows.iter().map(resource).collect();
    format::json(json!({
        "schemas": ["urn:ietf:params:scim:api:messages:2.0:ListResponse"],
        "totalResults": total,
        "startIndex": start,
        "itemsPerPage": resources.len(),
        "Resources": resources,
    }))
}

async fn show(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Response> {
    caller.require_admin()?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    format::json(resource(&find(&mut tx, parse_id(&id)?).await?))
}

async fn add(
    State(ctx): State<AppContext>,
    caller: Caller,
    Json(body): Json<Map<String, Value>>,
) -> Result<Response> {
    caller.require_admin()?;
    let person = Person::from_resource(&body, true)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO users \
           (user_name, external_id, display_name, email, active, preferred_language, languages, department, location, manager) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
    )
    .bind(&person.user_name)
    .bind(&person.external_id)
    .bind(&person.display_name)
    .bind(&person.email)
    .bind(person.active)
    .bind(&person.preferred_language)
    .bind(&person.languages)
    .bind(&person.department)
    .bind(&person.location)
    .bind(&person.manager)
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &caller.sub,
        "user.provisioned",
        &id.to_string(),
        json!({}),
    )
    .await?;
    let row = find(&mut tx, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(resource(&row))).into_response())
}

/// Locks the user, applies `edit`, and stores and audits what differs.
async fn change(
    ctx: &AppContext,
    caller: &Caller,
    id: uuid::Uuid,
    edit: impl FnOnce(&Person) -> Result<Person> + Send,
) -> Result<Value> {
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let row: Option<Value> =
        sqlx::query_scalar("SELECT to_jsonb(u) FROM users u WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let before: Person = serde_json::from_value(row.ok_or(Error::NotFound)?)?;
    let after = edit(&before)?;
    if after != before {
        sqlx::query(
            "UPDATE users SET user_name = $2, external_id = $3, display_name = $4, email = $5, \
               active = $6, preferred_language = $7, languages = $8, department = $9, location = $10, \
               manager = $11 WHERE id = $1",
        )
        .bind(id)
        .bind(&after.user_name)
        .bind(&after.external_id)
        .bind(&after.display_name)
        .bind(&after.email)
        .bind(after.active)
        .bind(&after.preferred_language)
        .bind(&after.languages)
        .bind(&after.department)
        .bind(&after.location)
        .bind(&after.manager)
        .execute(&mut *tx)
        .await?;
    }
    let subject = id.to_string();
    let attributes = after.changed_from(&before);
    if !attributes.is_empty() {
        let detail = json!({ "attributes": attributes });
        audit::record(&mut tx, &caller.sub, "user.updated", &subject, detail).await?;
    }
    if after.active != before.active {
        let action = if after.active {
            "user.activated"
        } else {
            "user.deactivated"
        };
        audit::record(&mut tx, &caller.sub, action, &subject, json!({})).await?;
    }
    let row = find(&mut tx, id).await?;
    tx.commit().await?;
    Ok(row)
}

/// Replaces the user: what is left out is cleared. `active` left out stays as it is, so that a
/// replacement cannot by silence let a deactivated person back in.
async fn replace(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
    Json(body): Json<Map<String, Value>>,
) -> Result<Response> {
    caller.require_admin()?;
    let row = change(&ctx, &caller, parse_id(&id)?, |before| {
        Person::from_resource(&body, before.active)
    });
    format::json(resource(&row.await?))
}

#[derive(Deserialize)]
struct Patch {
    #[serde(rename = "Operations")]
    operations: Vec<Operation>,
}

#[derive(Deserialize)]
struct Operation {
    op: String,
    path: Option<String>,
    #[serde(default)]
    value: Value,
}

impl Operation {
    fn apply(&self, person: &mut Person) -> Result<()> {
        let removes = match self.op.to_ascii_lowercase().as_str() {
            "add" | "replace" => false,
            "remove" => true,
            _ => return Err(refused("op must be add, replace or remove")),
        };
        if let Some(path) = &self.path {
            return person.set(path, (!removes).then_some(&self.value));
        }
        let Some(attributes) = self.value.as_object().filter(|_| !removes) else {
            return Err(refused("an operation needs a path or an object value"));
        };
        for (name, value) in attributes {
            person.set(name, Some(value))?;
        }
        Ok(())
    }
}

async fn patch(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
    Json(patch): Json<Patch>,
) -> Result<Response> {
    caller.require_admin()?;
    if patch.operations.is_empty() {
        return invalid("Operations is empty");
    }
    let row = change(&ctx, &caller, parse_id(&id)?, |before| {
        let mut person = before.clone();
        for operation in &patch.operations {
            operation.apply(&mut person)?;
        }
        person.complete()
    });
    format::json(resource(&row.await?))
}

/// Deactivates rather than deletes: the audit trail keeps referring to the person.
async fn deactivate(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Response> {
    caller.require_admin()?;
    change(&ctx, &caller, parse_id(&id)?, |before| {
        Ok(Person {
            active: false,
            ..before.clone()
        })
    })
    .await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
