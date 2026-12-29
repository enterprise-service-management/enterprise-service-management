# Sovereign On-Premises Podman Deployment Kit

Deploy Enterprise Service Management (PostgreSQL 19 + Rust API + SvelteKit BFF) on a sovereign
Linux VM with rootless Podman in under 15 minutes, keeping bearer tokens strictly server-side
inside the BFF.

## Prerequisites

- Rootless Podman and `podman compose`
- A TLS-terminating reverse proxy (Caddy, Nginx, or HAProxy) forwarding HTTPS to `127.0.0.1:3000`
- An OpenID Connect provider (e.g. Keycloak or Microsoft Entra ID) or the shared PASETO
  authentication service

## Quickstart

1. Export required environment variables (store them in a `0600` env file outside Git):
   ```bash
   export ESM_DB_OWNER_PASSWORD="..."
   export ESM_DB_APP_PASSWORD="..."
   export ESM_PUBLIC_ORIGIN="https://esm.example.gov.uk"
   export ESM_OIDC_ISSUER="https://idp.example.gov.uk/realms/main"
   export ESM_OIDC_AUDIENCE="esm"
   export ESM_OIDC_CLIENT_ID="esm-ui"
   ```
2. Start PostgreSQL and run database migrations with the owner role (`db migrate`), then create
   the non-superuser `esm_app` role (so PostgreSQL `FORCE ROW LEVEL SECURITY` is enforced).
3. Start the full stack:
   ```bash
   podman compose -f deploy/podman/compose.sovereign.yaml up -d --build
   ```
4. Sign in as an administrator and install built-in department starter packs (IT, HR SML,
   Facilities & Estates, Finance, Legal/FOI) from `/admin`.

## Not Yet Verified

- This compose template has not yet been tested end-to-end against a live production reverse proxy
  or real Microsoft Entra ID tenant. Complete an independent security review and backup/restore
  drill ([RECOVERY.md](../../RECOVERY.md)) before production use.
