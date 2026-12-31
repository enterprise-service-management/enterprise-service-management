#!/bin/sh
# Runs once, when the data directory is created. The service logs in as esm_runtime, which is subject to
# row-level security; only `db migrate` uses the owner.
set -eu
password=${ESM_DB_APP_PASSWORD:-$(cat /run/secrets/db_app_password)}
psql -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d "$POSTGRES_DB" -v password="$password" <<'SQL'
CREATE ROLE esm_app NOLOGIN NOSUPERUSER NOBYPASSRLS;
CREATE ROLE esm_runtime LOGIN NOSUPERUSER NOBYPASSRLS PASSWORD :'password';
GRANT esm_app TO esm_runtime;
-- Readiness reads the migration table, which db migrate creates later.
ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT SELECT ON TABLES TO esm_runtime;
SQL
