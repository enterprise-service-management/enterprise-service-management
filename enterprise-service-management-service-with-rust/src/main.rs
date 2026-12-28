//! The `enterprise-service-management` binary.

#![forbid(unsafe_code)]

#[tokio::main]
async fn main() -> axa::Result<()> {
    enterprise_service_management::app::run(axa::cli::parse(
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION"),
        env!("CARGO_PKG_DESCRIPTION"),
    ))
    .await
}
