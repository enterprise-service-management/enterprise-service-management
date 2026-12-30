# Evaluation: `sqlx` Offline Compile-Time Query Checking (`.sqlx/`)

Date: 2026-12-30

## Context

`enterprise-service-management-service-with-rust` uses `sqlx` 0.9 with dynamic `sqlx::query`, `sqlx::query_scalar`, and `sqlx::query_as` calls verified by a 51-test live PostgreSQL 19 integration suite (`AXA_TEST_DB_URL=... cargo test --workspace -- --include-ignored`), including forced Row-Level Security (`FORCE ROW LEVEL SECURITY`) cross-tenant isolation tests and a two-tenant backup/restore drill.

We evaluated switching queries to compile-time `sqlx::query!` / `query_scalar!` macros backed by a checked-in `.sqlx/` offline cache.

## Findings

1. **Benefits of `sqlx::query!` + `.sqlx/`**:
   - Catches missing columns (such as `updated_at`) and SQL type mismatches during `cargo check` before running integration tests.
   - Zero runtime overhead beyond prepared statements already cached by `sqlx`.

2. **Costs & friction in ESM's architecture**:
   - ESM heavily uses dynamic `jsonb_build_object(...)` / `to_jsonb(t) - 'tenant'` projections and `db::rows` helpers so tenant isolation and restricted-case column redaction happen cleanly inside PostgreSQL transactions. `sqlx::query!` requires explicit type overrides (`as "col!: serde_json::Value"`) on nearly every JSONB expression and cannot inspect queries assembled dynamically by helper functions (`db::rows`).
   - Maintaining `.sqlx/` adds a mandatory `cargo sqlx prepare --workspace` step on every schema migration or query change, increasing diff noise across 18+ migrations and requiring a running `esm_owner` PostgreSQL instance during every query edit.
   - `sqlx::query!` checks column syntax and types against a superuser schema, **not** forced RLS policies (`esm_app` role), cross-tenant leakage, or restricted-department visibility rules — which are the highest-risk failure modes in ESM.

## Decision

**Keep dynamic `sqlx::query` / `query_scalar` / `query_as` paired with mandatory live PostgreSQL 19 integration tests (`make test-service`).**

Revisit `.sqlx/` only if the service grows beyond ~100 route modules or introduces complex multi-column struct projections where compile-time column verification outweighs `.sqlx/` maintenance churn. Every new query must continue to be covered by an integration test running under the non-superuser `esm_app` role with forced RLS active.
