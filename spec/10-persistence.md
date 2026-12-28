## 10. Persistence

PostgreSQL 19; migrations in the service's `migrations/`, run by sqlx. Never edit a released one.

Database triggers, not only code, make the audit log append-only, published workflow versions immutable and a
request's content fixed. The migration creates the role `esm_app` and grants it to the migrating user; a service that
connects as a different user needs `GRANT esm_app TO <user>`. The `tenants` table is not row-secured: it holds only
ids and case counters.
