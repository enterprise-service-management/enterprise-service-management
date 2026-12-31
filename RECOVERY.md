# Backups, recovery and high availability

Use `make test-recovery` for a local drill. Use the [restore procedure](#restore-into-isolation)
for a trusted archive. **Never start an API or worker on an unchecked restore.** Both start
retention, escalation and webhook jobs immediately.

## Run the drill

From the repository root, with Rust and Podman running, run `make test-recovery`. This also
runs under `make test`. It uses the PostgreSQL 19 tools in the test container and needs no
access to a live deployment.

The drill creates two synthetic tenants through the Rust router, backs up their database and
restores it under a new name on the same test server. It refuses a reused directory, an existing
database and a damaged archive. It checks migration status, forced row security, cross-tenant
denials, legal holds, form data, workflow tasks, audit history and verification, retry behaviour,
empty rate counters and the next case number. Success ends with `test recovery_drill ... ok`.
A failed run may leave an `esm_drill_` database in the test instance. The drill starts no jobs.

Repeat with an actual protected backup in an isolated environment on a separate cluster before
relying on recovery. Record the release, archive time and digest, latest recovered event, elapsed
time to a usable service, missing writes, operator and result in the private operations log.
Include retrieval, key access, reconciliation and validation in the measured time. Repeat after
schema, infrastructure and backup changes.

## Back up the database

1. Agree the maximum acceptable data loss (RPO), outage (RTO), retention and drill frequency
   with the service owner. These are [open decisions](spec/16-open-questions.md). Schedule
   backups externally and alert on failed runs, stale copies and failed drills.
2. Use PostgreSQL 19 client tools (`psql`, `pg_dump`, `pg_restore`, `createdb`) and
   `sha256sum` or `shasum`. Configure libpq with a single primary host, verified TLS and a
   protected credential file. The examples use separately configured service profiles.
   The helper accepts a plain database name of up to 63 lowercase letters, digits or underscores.
3. Use a dedicated backup identity with read access to all data and the ability to bypass
   forced row security. The [dump](https://www.postgresql.org/docs/current/app-pgdump.html)
   must cover all tenants. Keep this privilege away from the runtime. Avoid migrations during
   backup. Use a private encrypted volume outside the checkout. Its parent directory must exist.

```sh
archive="/secure/esm/$(date -u +%Y%m%dT%H%M%SZ)"
PGSERVICE=esm_backup scripts/esm-db backup enterprise_service_management "$archive"
```

On exit zero, copy the entire new directory (`esm.dump` and `SHA256`) to protected, encrypted
storage in another failure domain. Keep an independently authenticated digest and the release
identifier. A local checksum detects accidental damage only. Quarantine failed directories and
retry with a fresh name. Never publish a partial dump or send its contents to logs.

The dump includes **all tenants' case content and attached files**. Restrict and
audit access. Expire all copies under the agreed policy, accounting for legal holds and erasures.
The archive includes SQLx migration history, policies, object grants, queued work and retry
receipts. It omits transient request counts. Protect cluster roles, configuration, deployment
secrets, authentication systems and external audit anchors separately.

### Keep the secret key

Webhook, connector and federation signing secrets, and AI provider keys, are sealed in the database
with `ESM_SECRET_KEY` (or `ESM_SECRET_KEY_FILE`). The key is not in the dump. **Back it up in your
secret store, apart from the database, and keep it as long as any backup sealed with it.** During a
rotation keep `ESM_SECRET_KEY_PREVIOUS` too. A restore without the key cannot open any of those
secrets: deliveries and calls that need them fail, and each integration has to be registered again
with a new secret. Secrets stored while no key was set are plain text in the database and in every
dump, until an administrator of each tenant calls `POST /api/compliance/rotate-secrets`.

A logical dump gives a snapshot. For a shorter recovery interval, arrange physical base backups
and continuous WAL archiving with the database operator. Monitor gaps and test
[point-in-time recovery](https://www.postgresql.org/docs/current/continuous-archiving.html)
separately. WAL cannot be applied to this dump.

## Restore into isolation

1. Stop traffic, workers and gateway polling for a real cutover. Fence the old writer. For a
   rehearsal, leave production alone and isolate the target from users, mail and external
   webhooks. Verify the archive source and independent digest first. A
   [restore](https://www.postgresql.org/docs/current/app-pgrestore.html) can execute code
   supplied by the source database.
2. Use a dedicated PostgreSQL 19 cluster with matching encoding and locale. Pin the recovery
   profile to that one host. Provision the roles referenced by grants first. On a new cluster
   create the application role once as shown below. Use a recovery owner with access to
   `postgres`, permission to create databases and authority to restore the schema and grants.

```sh
# Set archive to the absolute path of the retrieved directory on the recovery host.
export PGSERVICE=esm_recovery
psql -X -w -v ON_ERROR_STOP=1 -d postgres \
  -c 'CREATE ROLE esm_app NOLOGIN NOSUPERUSER NOBYPASSRLS'
scripts/esm-db restore esm_recovered "$archive"

# After restoring, for an existing restricted runtime login named esm_runtime
psql -X -w -v ON_ERROR_STOP=1 -d esm_recovered \
  -c 'GRANT esm_app TO esm_runtime' \
  -c 'GRANT SELECT ON public._sqlx_migrations TO esm_runtime'
```

3. The helper checks the checksum, archive catalogue and role before creating a database
   from `template0`. It restores in one transaction with ownership assigned to the restoring
   user. An existing name fails. If a restore fails, keep the target isolated, diagnose the
   failure and retry with a new name. The helper never drops a database.
4. Check the release against the restored migration history. Review changes since the snapshot
   against independent records, especially erasures, legal holds, SCIM deactivations, access
   changes and rotated secrets. Resolve discrepancies before allowing jobs or users. If that
   requires a later recovery point or an audited repair, keep the service offline. There is no
   automatic reconciliation or switch to pause jobs.
5. Compare queued deliveries with downstream receipts. Have receivers deduplicate by webhook
   id and mail gateways by reply Message-ID. A delivery may have succeeded after the snapshot.
   Check recent requests before retrying because post-snapshot receipts may be missing.
6. Confirm runtime access. Use the matching release, the `ESM_SECRET_KEY` that sealed the
   snapshot's secrets and a private validation route.
   Check readiness, then use a tenant administrator for `GET /api/audit/verify` in every
   tenant. Compare `GET /api/audit?after=…` sequence numbers and hashes to external anchors
   for the recovery point. An intact chain alone cannot detect a lost tail. Verify known
   records, holds, denied access across tenants and a new write in a test tenant.
7. Open traffic only after sign-off. Watch job errors, duplicate deliveries and application
   failures. On failure, stop writes and isolate the target. Reconcile any new writes before
   switching databases again. Dispose of rehearsal data under the same controls as backups.

## Deploy across failure domains

- Use a PostgreSQL primary and a monitored standby in separate failure domains. Route **all**
  API instances to the writer endpoint. Even authenticated reads update admission counters.
  Choose synchronous or asynchronous replication against the agreed data loss and availability
  targets. Monitor lag, disk capacity, archive age and connection use.
- Run migrations once with the owner using `enterprise-service-management db migrate`.
  For incompatible changes, drain and stop the old release first. Run at least two API replicas
  behind a health-aware load balancer with `APP_ENV=production`, `DB_AUTO_MIGRATE=false` and
  identical sign-on and rate settings and the same `ESM_SECRET_KEY`. Set `DB_URL` via a secret store with verified TLS.
  Budget `DB_MAX_CONNECTIONS` across all processes, including rollout overlap.
- Give the separate runtime login membership in `esm_app` with inheritance and permission
  to set the role. Grant it `SELECT` on `public._sqlx_migrations` for readiness. Keep it
  outside the owner, superuser and row-security bypass roles. Test `/_health/startup`,
  route traffic only to `/_health/ready` successes and use `/_health/live` for liveness.
- Run the [UI](enterprise-service-management-ui-with-svelte/README.md#deploy) behind a
  trusted TLS proxy with `ESM_API_URL` pointing to the API balancer. Use session affinity
  for direct OpenID Connect. A lost UI process requires its users to sign in again. Plan
  redundancy for the identity service and gateway too.
- Rehearse [failover](https://www.postgresql.org/docs/current/warm-standby-failover.html).
  Remove the failed writer from service and fence it before promoting a standby. Check replay
  lag, promote one writer through the cluster manager, redirect the endpoint and reconnect
  pools. Verify readiness, audit and writes, then rebuild standby capacity. Rate windows
  may reset. Use the same idempotency key for eligible retries within 24 hours.

The repository supplies a development Compose stack. Production orchestration, backup scheduling,
key management, automatic failover and measured recovery guarantees remain operator work.
