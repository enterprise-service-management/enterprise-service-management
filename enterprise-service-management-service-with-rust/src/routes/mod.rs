//! The HTTP API (spec §9).

use axa::{Error, error::ErrorDetail, routes::Routes};
use axum::http::StatusCode;

mod admin;
mod cases;
mod channels;
mod insight;
mod knowledge;
mod scim;

/// Every route group.
#[must_use]
pub fn all() -> Vec<Routes> {
    vec![
        admin::routes(),
        cases::routes(),
        knowledge::routes(),
        insight::routes(),
        channels::routes(),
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
