# Sovereign On-Premises Podman Deployment Kit

Deploy Enterprise Service Management (PostgreSQL 19 + Rust API + SvelteKit BFF) on a sovereign
Linux VM with rootless Podman in under 15 minutes, keeping bearer tokens strictly server-side
inside the BFF.

## Prerequisites

- Rootless Podman and `podman compose`
- A TLS-terminating reverse proxy (Caddy, Nginx, or HAProxy) forwarding HTTPS to `127.0.0.1:3000`. It must write
  `X-Forwarded-For` (Caddy does; Nginx `proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;`; HAProxy
  `option forwardfor`) and `X-Forwarded-Proto`. Without the first, the UI's API calls answer 500
- An OpenID Connect provider (e.g. Keycloak or Microsoft Entra ID) or the shared PASETO
  authentication service

## Quickstart

1. Make the database's TLS certificate, once, outside the repository. The service verifies it, so keep the
   names as they are:
   ```bash
   mkdir -m 700 -p ~/.config/esm && cd ~/.config/esm
   openssl req -x509 -newkey rsa:2048 -nodes -days 825 -keyout db.key -out db.crt -subj /CN=postgres \
     -addext subjectAltName=DNS:postgres,DNS:esm-postgres -addext basicConstraints=critical,CA:FALSE
   chmod 600 db.key
   ```
2. Export the settings (store them in a `0600` env file outside Git). Use letters and digits in the database
   passwords, which become part of a URL:
   ```bash
   export ESM_DB_OWNER_PASSWORD="..."      # openssl rand -hex 24
   export ESM_DB_APP_PASSWORD="..."        # openssl rand -hex 24
   export ESM_DB_TLS_CERT="$HOME/.config/esm/db.crt"
   export ESM_DB_TLS_KEY="$HOME/.config/esm/db.key"
   export ESM_SECRET_KEY="..."             # openssl rand -hex 32. Required to store any integration secret.
                                           # Keep a copy: losing it loses every stored secret
   export ESM_PUBLIC_ORIGIN="https://esm.example.gov.uk"
   export ESM_OIDC_ISSUER="https://idp.example.gov.uk/realms/main"
   export ESM_OIDC_AUDIENCES="esm"
   # Required: without it a token names no tenant and every request is refused.
   export ESM_OIDC_ROLE_MAP='{"esm.admin":{"tenant":["your-tenant"],"access":["admin"]},"esm.dept.it":{"tenant":["your-tenant"],"access":["write"],"dept":["it"]},"esm.user":{"tenant":["your-tenant"],"access":["write"]}}'
   export ESM_OIDC_CLIENT_ID="esm-ui"
   export ESM_OIDC_CLIENT_SECRET="..."     # leave unset for a public client
   export ESM_OIDC_DIRECT_ENABLED="true"   # shows the sign-in button
   ```
   For Microsoft Entra ID, follow [its guide](../identity/entra-id-oidc-scim.md), which needs more settings. If your
   provider's SCIM `externalId` is a claim other than `oid`, name it in `ESM_OIDC_USER_CLAIM`. To
   use the shared authentication service instead of OpenID Connect, set `ESM_PASETO_KEYS_URL` and
   `AUTH_API_URL`.
3. Build and start the stack. PostgreSQL starts with TLS, the `migrate` service migrates with the owner and
   exits, and the API runs as `esm_runtime`, a login subject to row-level security:
   ```bash
   podman compose -f deploy/podman/compose.sovereign.yaml up -d --build
   ```
4. Sign in as an administrator and install built-in department starter packs (IT, HR SML,
   Facilities & Estates, Finance, Legal/FOI) from `/admin`.

The web UI has the fixed address `10.231.57.10` on the stack's own network, and the API is told to trust only it
for forwarded client addresses. If that subnet is taken, set both `ESM_SUBNET` and `ESM_UI_ADDRESS`.

The database accounts are created when the data volume is first made. Changing a password later means changing
it in PostgreSQL too.

## Not Yet Verified

- `scripts/test-deploy compose-kit` starts this stack with a stand-in identity provider. It has not been tested
  behind a production reverse proxy or against a real Microsoft Entra ID tenant. Complete an independent security review and backup/restore
  drill ([RECOVERY.md](../../RECOVERY.md)) before production use.
