# Sovereign Podman Quadlet Bundle (systemd)

Rootless systemd Quadlet units for running Enterprise Service Management on a single sovereign Linux VM (RHEL, Fedora, Debian, Ubuntu) with Podman secrets, read-only container filesystems, dropped capabilities, and a localhost-only UI listener behind your TLS reverse proxy.

> **Status**: Not yet tested on a live systemd/Podman host. No pre-built container images are published; build `localhost/esm-service:latest` and `localhost/esm-ui:latest` locally from the repository `Containerfile`s.

## Setup

1. Build the local images with Podman:
   ```bash
   podman build --format docker -t localhost/esm-service:latest enterprise-service-management-service-with-rust
   podman build -t localhost/esm-ui:latest enterprise-service-management-ui-with-svelte
   ```
2. Create Podman secrets (never commit real values):
   ```bash
   printf '%s' '<strong-owner-password>' | podman secret create esm_db_owner_password -
   printf '%s' 'postgres://esm_app:<app-password>@esm-postgres:5432/esm' | podman secret create esm_database_url -
   openssl rand -hex 32 | tr -d '\n' | podman secret create esm_secret_key -
   printf '%s' '<oidc-client-secret>' | podman secret create esm_oidc_client_secret -
   ```
3. Copy the unit files to `~/.config/containers/systemd/`, create `~/.config/esm/service.env` (OIDC/PASETO settings) and `~/.config/esm/ui.env` (`ORIGIN=https://esm.example.gov.uk`, `ESM_OIDC_ISSUER`, `ESM_OIDC_CLIENT_ID`), then reload systemd:
   ```bash
   systemctl --user daemon-reload
   systemctl --user start esm-postgres.service esm-service.service esm-ui.service
   ```
4. Run database migrations using `esm_owner` before routing live traffic, and place Caddy, Nginx, or HAProxy in front of `127.0.0.1:3000` with TLS.
