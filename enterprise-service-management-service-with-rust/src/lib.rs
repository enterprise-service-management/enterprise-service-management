//! Enterprise service management: the HTTP service. Pure rules live in `enterprise-service-management-domain`.

#![forbid(unsafe_code)]

pub mod app;
pub mod audit;
pub mod auth;
pub mod db;
pub mod jobs;
mod limits;
pub mod oidc;
pub mod routes;

/// The embedded migrations.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");
