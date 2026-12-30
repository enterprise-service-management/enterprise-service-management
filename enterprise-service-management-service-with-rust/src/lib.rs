//! Enterprise service management: the HTTP service. Pure rules live in `enterprise-service-management-domain`.

#![forbid(unsafe_code)]

pub mod app;
pub mod audit;
pub mod auth;
pub mod db;
pub mod ip_allowlist;
pub mod jobs;
mod limits;
pub mod mail_worker;
pub use axa::oidc;
pub mod routes;
pub mod secrets;

/// The embedded migrations.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");
