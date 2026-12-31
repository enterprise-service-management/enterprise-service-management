# Sovereign Podman Quadlet Bundle (systemd)

Rootless systemd Quadlet units for running Enterprise Service Management on a single sovereign Linux VM (RHEL, Fedora, Debian, Ubuntu) with Podman secrets, read-only container filesystems, dropped capabilities, and a localhost-only UI listener behind your TLS reverse proxy.

> **Status**: Not yet tested on a live systemd host. `scripts/test-deploy quadlet` runs the commands Quadlet's
> generator writes for these units; systemd's ordering and restarts are not exercised. Podman 5 or later. No pre-built container images are published; build `localhost/esm-service:latest` and `localhost/esm-ui:latest` locally from the repository `Containerfile`s.

## Setup

1. Build the local images with Podman, from the repository root:
   ```bash
   podman build --format docker -t localhost/esm-service:latest -f enterprise-service-management-service-with-rust/Containerfile .
   podman build -t localhost/esm-ui:latest enterprise-service-management-ui-with-svelte
   ```
2. Put the database scripts in place and make the database's TLS certificate. The service verifies it, so keep
   the names as they are:
   ```bash
   mkdir -m 700 -p ~/.config/esm
   cp deploy/podman/postgres/entrypoint.sh deploy/podman/postgres/initdb.sh ~/.config/esm/
   openssl req -x509 -newkey rsa:2048 -nodes -days 825 -keyout ~/.config/esm/db.key -out ~/.config/esm/db.crt \
     -subj /CN=postgres -addext subjectAltName=DNS:postgres,DNS:esm-postgres -addext basicConstraints=critical,CA:FALSE
   chmod 600 ~/.config/esm/db.key
   ```
3. Create Podman secrets (never commit real values). Use letters and digits in the passwords:
   ```bash
   owner='<strong-owner-password>' app='<strong-app-password>'
   tls='sslmode=verify-full&sslrootcert=/run/secrets/db_tls_cert'
   printf '%s' "$owner" | podman secret create esm_db_owner_password -
   printf '%s' "$app" | podman secret create esm_db_app_password -
   printf '%s' "postgres://esm_owner:$owner@esm-postgres:5432/esm?$tls" | podman secret create esm_migration_database_url -
   printf '%s' "postgres://esm_runtime:$app@esm-postgres:5432/esm?$tls" | podman secret create esm_database_url -
   podman secret create esm_db_tls_cert ~/.config/esm/db.crt
   podman secret create esm_db_tls_key ~/.config/esm/db.key
   openssl rand -hex 32 | tr -d '\n' | podman secret create esm_secret_key -
   printf '%s' '<oidc-client-secret>' | podman secret create esm_oidc_client_secret -
   ```
   Keep a protected copy of `esm_secret_key`: in production the API stores no integration secret without a key,
   and a database restore without it cannot open any stored secret.
4. Copy the unit files to `~/.config/containers/systemd/`, create `~/.config/esm/service.env` and
   `~/.config/esm/ui.env`, then reload systemd. `service.env` holds the sign-on settings, for example
   `ESM_OIDC_ISSUER`, `ESM_OIDC_AUDIENCES` and `ESM_OIDC_ROLE_MAP` (without a role map a token names no tenant
   and every request is refused: see [the compose kit](../podman/README.md)), or `ESM_PASETO_KEYS_URL`.
   `ui.env` holds `ORIGIN=https://esm.example.gov.uk`, `PUBLIC_OIDC_DIRECT_ENABLED=true`, `OIDC_ISSUER` and
   `OIDC_CLIENT_ID`, or `AUTH_API_URL` for the shared authentication service.
   ```bash
   systemctl --user daemon-reload
   systemctl --user start esm-ui.service
   ```
   That starts the database, the migrations (`esm-migrate.service`, with the owner) and the API first.
5. Place Caddy, Nginx, or HAProxy in front of `127.0.0.1:3000` with TLS. It must write `X-Forwarded-For` and
   `X-Forwarded-Proto`: without the first, the UI's API calls answer 500 (`ADDRESS_HEADER` in
   `esm-ui.container`).
