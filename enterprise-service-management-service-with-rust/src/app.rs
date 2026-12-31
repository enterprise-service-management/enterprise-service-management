//! Boot: configuration, database, router, server and background jobs.

use axa::{
    AppContext, Environment, Error, Result,
    cli::{Cli, Command, DbCommand},
    config::{Defaults, MB},
    health::Checks,
    server,
};
use axum::{
    Router,
    extract::Request,
    middleware::{Next, from_fn, from_fn_with_state},
};

use crate::{MIGRATOR, auth, jobs, routes, secrets};

fn defaults() -> Defaults {
    Defaults {
        database: "enterprise_service_management",
        port: 1241,
        production_port: None,
        body_limit: 2 * MB,
        max_connections: 10,
        ..Defaults::default()
    }
}

/// The whole router, with the authentication guard inside the standard middleware.
///
/// # Errors
///
/// When a route table is invalid.
pub fn router(ctx: &AppContext, sign_on: impl Into<auth::Auth>) -> Result<Router> {
    let gate = auth::gate(sign_on.into());
    let limits = crate::limits::Limits::from_env()?;
    let signed = crate::limits::SignedLimit::from_env()?;
    let production = ctx.environment.is_production_like();
    routes::table().into_app_with(ctx.clone(), |router| {
        Ok(router
            .layer(axum::Extension(limits))
            .layer(from_fn_with_state(signed, crate::limits::signed))
            // A secret is never stored in the clear by a production service.
            .layer(from_fn(move |request: Request, next: Next| {
                secrets::requiring_key(production, next.run(request))
            }))
            .layer(from_fn_with_state(gate, auth::middleware)))
    })
}

/// Runs one command from the command line.
///
/// # Errors
///
/// When the configuration is refused or the command fails.
pub async fn run(cli: Cli) -> Result<()> {
    let environment: Environment = cli.environment();
    if matches!(cli.command, Command::Check) {
        return axa::cli::check(&environment, &defaults());
    }
    if let Command::Health { ready, port } = cli.command {
        return axa::cli::health(&environment, &defaults(), ready, port).await;
    }
    let config = cli.config(&environment, &defaults())?;
    axa::logger::init("enterprise_service_management", &config.logger);
    let db = axa::db::connect(&config.database).await?;
    let mut ctx = AppContext::new(environment, db, config);
    let pool = ctx.db.clone();
    ctx.health_checks = Checks::new().migrations(move || {
        let pool = pool.clone();
        async move { axa::postgres_sqlx::pending(&pool, &MIGRATOR).await }
    });

    match cli.command {
        Command::Db {
            command: DbCommand::Migrate,
        } => axa::postgres_sqlx::migrate(&ctx.db, &MIGRATOR)
            .await
            .map_err(Error::wrap),
        Command::Start { worker, all, .. } => {
            if ctx.config.database.auto_migrate {
                axa::postgres_sqlx::migrate(&ctx.db, &MIGRATOR)
                    .await
                    .map_err(Error::wrap)?;
            }
            // `start` serves and runs the jobs; `--worker` runs only the jobs.
            let jobs = jobs::spawn(ctx.db.clone(), ctx.environment.is_production_like());
            if worker && !all {
                server::shutdown_signal().await;
            } else {
                let sign_on = auth::Auth::from_env().await?;
                let _refresh = sign_on.spawn_key_refresh();
                let app = router(&ctx, sign_on)?;
                server::serve(app, &ctx.config.server).await?;
            }
            jobs.abort();
            Ok(())
        }
        _ => Err(Error::string(
            "supported commands: start, db migrate, check, health",
        )),
    }
}
