# ESM Sovereign Helm Chart

Reference Kubernetes Helm chart deploying the Rust API service and SvelteKit BFF UI with:
- Non-root, read-only root filesystems, dropped Linux capabilities, and `RuntimeDefault` seccomp profiles
- `NetworkPolicy` restricting API service ingress to the UI BFF pods by default (bearing tokens never reach the browser)
- External `Secret` references for `DB_URL`, `ESM_SECRET_KEY`, and `OIDC_CLIENT_SECRET` (no secrets in `values.yaml`)
- Native `/_health/live`, `/_health/ready`, and `/_health/startup` probes

## Before installing

1. Build and push both images from the repository root:
   ```bash
   podman build --format docker -t <registry>/esm/service:0.2.0 -f enterprise-service-management-service-with-rust/Containerfile .
   podman build -t <registry>/esm/ui:0.2.0 enterprise-service-management-ui-with-svelte
   ```
2. Provide a PostgreSQL 19 database with TLS. The chart does not run one. Create the service's login, which
   must not be the owner, a superuser or able to bypass row-level security, as the database owner:
   ```sql
   CREATE ROLE esm_app NOLOGIN NOSUPERUSER NOBYPASSRLS;
   CREATE ROLE esm_runtime LOGIN NOSUPERUSER NOBYPASSRLS PASSWORD '...';
   GRANT esm_app TO esm_runtime;
   ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT SELECT ON TABLES TO esm_runtime; -- readiness
   ```
3. Migrate with the owner, before installing and before each upgrade. The chart does not do this:
   ```bash
   podman run --rm -e DB_URL='postgres://<owner>:...@<host>/<database>?sslmode=verify-full' \
     <registry>/esm/service:0.2.0 db migrate
   ```
   For a private certificate authority, mount its certificate and add `&sslrootcert=<path>` to the address. The
   chart mounts no certificate, so its own `DB_URL` then needs a publicly trusted certificate or `sslmode=require`.
4. Create the secret `esm-service-secrets` with `DB_URL` (the `esm_runtime` login) and `ESM_SECRET_KEY`
   (`openssl rand -hex 32`), and keep a copy of the key: in production the API stores no webhook, connector,
   federation or AI provider secret without it, and a restored database cannot open them without it. Set
   the sign-on values in [`values.yaml`](values.yaml). `ui.oidc.*` configures the web UI and `service.oidc.*` the
   API: give both the same provider.
5. The web UI needs TLS in front (an Ingress, not included) that writes `X-Forwarded-For` and
   `X-Forwarded-Proto`. Without `X-Forwarded-For` its API calls answer 500. Set `service.trustedProxies` to the
   addresses of the web UI's pods, or the API judges the UI's address instead of the browser's.

> **Status**: `scripts/test-deploy helm` renders the chart and runs the service with the environment it gives, on
> Podman. It has not been installed on a Kubernetes cluster, so probes, the NetworkPolicy and the pod security
> settings are unverified. Container images are not published yet.
