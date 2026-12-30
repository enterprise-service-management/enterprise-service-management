//! The HTTP API (spec §9).

use axa::{
    Error,
    error::ErrorDetail,
    routes::{AppRoutes, Routes},
};
use axum::http::StatusCode;

mod admin;
pub mod ai;
mod attachments;
mod cases;
mod changes;
mod channels;
mod config;
mod connectors;
mod cover;
pub(crate) mod email;
pub mod federation;
mod flows;
mod idempotency;
mod insight;
mod knowledge;
mod macros;
mod mcp;
mod notifications;
mod packs;
mod runbooks;
pub(crate) mod schedules;
mod scim;
mod search;
mod status;

/// Offset within the rows visible to the caller. Preserve each route's original page size.
#[derive(serde::Deserialize)]
struct Page {
    limit: Option<u32>,
    #[serde(default)]
    offset: u32,
}

impl Page {
    fn bounds(&self, maximum: u32) -> axa::Result<(i64, i64)> {
        let limit = self.limit.unwrap_or(maximum);
        if !(1..=maximum).contains(&limit) {
            return invalid(format!("limit is from 1 to {maximum}"));
        }
        Ok((i64::from(limit), i64::from(self.offset)))
    }
}

/// All handlers, including the framework health probes, for both serving and contract tests.
#[must_use]
pub fn table() -> AppRoutes {
    all()
        .into_iter()
        .fold(AppRoutes::with_default_routes(), AppRoutes::add_route)
}

async fn openapi(_caller: crate::auth::Caller) -> impl axum::response::IntoResponse {
    (
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        include_str!("../../openapi.json"),
    )
}

/// Every route group.
#[must_use]
pub fn all() -> Vec<Routes> {
    vec![
        Routes::new().add("/api/openapi.json", axum::routing::get(openapi)),
        admin::routes(),
        ai::routes(),
        attachments::routes(),
        cases::routes(),
        cases::retention::routes(),
        changes::routes(),
        cover::routes(),
        notifications::routes(),
        knowledge::routes(),
        flows::routes(),
        macros::routes(),
        mcp::routes(),
        packs::routes(),
        runbooks::routes(),
        schedules::routes(),
        search::routes(),
        status::routes(),
        insight::routes(),
        channels::routes(),
        config::routes(),
        connectors::routes(),
        email::routes(),
        federation::routes(),
        scim::routes(),
    ]
}

/// A `422` naming what is wrong.
pub(crate) fn invalid<T>(why: impl Into<String>) -> axa::Result<T> {
    let why = why.into();
    Err(Error::CustomError(
        StatusCode::UNPROCESSABLE_ENTITY,
        ErrorDetail::new("invalid", why),
    ))
}

/// A record id from a path; anything else does not exist.
pub(crate) fn id(text: &str) -> axa::Result<uuid::Uuid> {
    text.parse().map_err(|_| Error::NotFound)
}
