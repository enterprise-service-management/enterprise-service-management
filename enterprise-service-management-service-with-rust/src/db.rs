//! Every statement runs in a transaction confined to one tenant by row-level security (spec §10).

use axa::Result;
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};

/// A tenant's transaction.
pub type Tx = Transaction<'static, Postgres>;

/// Begins a transaction that can see and write only `tenant`'s rows.
///
/// # Errors
///
/// When the database refuses.
pub async fn begin(pool: &PgPool, tenant: &str) -> Result<Tx> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET LOCAL ROLE esm_app")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SELECT set_config('esm.tenant', $1, true)")
        .bind(tenant)
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

/// The rows of `query` as a JSON array. `query` is one `SELECT` with every value bound.
///
/// # Errors
///
/// When the database refuses.
pub async fn rows(tx: &mut Tx, query: &'static str, binds: &[&str]) -> Result<Vec<Value>> {
    let mut q = sqlx::query_scalar::<_, Value>(query);
    for b in binds {
        q = q.bind(*b);
    }
    Ok(q.fetch_all(&mut **tx).await?)
}
