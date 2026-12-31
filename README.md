# Enterprise Service Management

One front door for requests to HR, finance, legal, facilities and IT: a service catalogue, cases, cross-department
workflows with approvals, SLAs, self-service answers, a tamper-evident audit log and analytics. Multi-tenant.

**Version 0.1.0.** Not production ready. [What is and is not built](spec/14-implementation-status.md).

## Try it

Needs Podman, Rust (see `rust-toolchain.toml`), Node 26 and pnpm.

```sh
cd enterprise-service-management-service-with-rust
export ESM_PASETO_KEYS="$(cargo run -q --example dev_token -- keys)"    # DEVELOPMENT ONLY: a public key
POSTGRES_PASSWORD=change-me podman compose -f ../compose.yaml up -d --build --wait
ADMIN="$(cargo run -q --example dev_token -- token admin demo access=write access=admin dept=hr dept=it dept=facilities)"
ESM_TOKEN="$ADMIN" node ../scripts/seed-demo.mjs
curl -s -H "authorization: Bearer $ADMIN" http://127.0.0.1:1241/api/catalogue
```

That exercises the API. **The web UI signs people in** with an emailed link or an OpenID Connect provider, so it
also needs one of those: see [its README](enterprise-service-management-ui-with-svelte/README.md#sign-in).

The API is published on port 1241; set `ESM_PORT` if that is taken, and point `ESM_API_URL` at it for the seed
script and the UI. The person who raises a request cannot approve it, so a second HR user approves.

## API reference

The [OpenAPI document](enterprise-service-management-service-with-rust/openapi.json) covers the HTTP service.
To save the copy served by the demo above, use its development token. On another instance, use any
valid bearer token for that service.

```sh
curl -fsS -H "Authorization: Bearer $ADMIN" http://127.0.0.1:1241/api/openapi.json -o esm-api.json
```

Update the document with each API change. The service tests compare it with the mounted routes,
including health probes and SCIM. See [the API spec](spec/09-api-surface.md) for access and usage details.

## Service settings

Environment variables. A blank value counts as unset. The [deployment kits](deploy/) set the ones a deployment needs;
the web UI's are in [its README](enterprise-service-management-ui-with-svelte/README.md).

| Setting | Meaning |
| --- | --- |
| `DB_URL` | PostgreSQL connection. In production it must ask for TLS (`sslmode=require` or stronger), unless `DB_ALLOW_INSECURE=true` |
| `DB_AUTO_MIGRATE`, `DB_MAX_CONNECTIONS` | Migrate at start (leave off in production and run `db migrate` with the owner); pool size |
| `PORT` | Listening port, 1241 |
| `APP_ENV` | `production` in the image |
| `TRUSTED_PROXIES` | Addresses of the proxies, the web UI among them, whose `X-Forwarded-For` is believed. None by default |
| `ESM_PASETO_KEYS`, `ESM_PASETO_KEYS_FILE`, `ESM_PASETO_KEYS_URL` | Public keys of the shared authentication service; a URL is polled for rotation |
| `ESM_PASETO_KEYS_REFRESH_SECS` | How often the URL is polled: 3600; `0` never |
| `ESM_TOKEN_ISSUER`, `ESM_TOKEN_AUDIENCE` | Expected in those tokens: `authentication-service`, `main-x-service` |
| `ESM_OIDC_ISSUER`, `ESM_OIDC_AUDIENCES` | Accept access tokens of an OpenID Connect provider |
| `ESM_OIDC_ROLE_MAP` or `ESM_OIDC_ROLE_MAP_FILE`, `ESM_OIDC_ROLES_CLAIM` | JSON from a role to tenant and attributes, and the claim holding the roles (`roles`) |
| `ESM_OIDC_REQUIRE_VERIFIED_EMAIL` | `true` by default: a token without `email_verified` is refused |
| `ESM_OIDC_USER_CLAIM` | Token claim compared with a SCIM user's `externalId`, so deactivation refuses a live token: `oid`, Microsoft Entra ID's object id |
| `ESM_SECRET_KEY` or `ESM_SECRET_KEY_FILE` | 32 bytes (64 hex characters or base64) that seal stored integration secrets. Production stores none without it. [Back it up](RECOVERY.md) |
| `ESM_SECRET_KEY_PREVIOUS` or `ESM_SECRET_KEY_PREVIOUS_FILE` | The old key, during a rotation |
| `ESM_ADMIN_IP_ALLOWLIST` | Addresses or CIDR blocks allowed to reach the administration routes ([list](spec/09-api-surface.md#traffic-and-retries)) |
| `ESM_READS_PER_MINUTE`, `ESM_WRITES_PER_MINUTE` | Per subject and tenant: 600 and 120 |
| `ESM_SIGNED_REQUESTS_PER_MINUTE` | Per client address on the signed endpoints (Slack, Teams, federation): 600 |
| `ESM_CLAMAV_ADDR` | `host:port` of a ClamAV daemon that scans uploads; unset, only the EICAR test file is caught |
| `ESM_OCR_URL` | An OCR sidecar for images and scanned PDFs; in production plain HTTP only on a private network |
| `ESM_AI_MAX_TOKENS` | Longest answer asked of the AI provider: 500 (1 to 100000) |
| `ESM_SLACK_SIGNING_SECRET`, `ESM_SLACK_TENANT` | Turn on the Slack command: the app's signing secret and the tenant it writes to |
| `ESM_TEAMS_SIGNING_SECRET`, `ESM_TEAMS_TENANT` | Turn on the Microsoft Teams command: the outgoing webhook's secret (base64) and the tenant |
| `ESM_GRAPH_TENANT`, `ESM_GRAPH_MAILBOX`, `ESM_GRAPH_CATALOGUE_KEY` | With a token, turn on the Microsoft Graph mail worker: tenant, mailbox, and the catalogue item new mail opens |
| `ESM_GRAPH_TOKEN` or `ESM_GRAPH_TOKEN_FILE` | Its bearer token. The service does not obtain or renew one; a file is read again at each poll |
| `ESM_GRAPH_GATEWAY_ID`, `ESM_GRAPH_API_BASE` | Subject the worker acts as (`graph-worker`), and the API's address (Microsoft's) |

## Traffic and retries

The service allows 600 reads and 120 writes per minute per subject in each provisioned tenant.
Set `ESM_READS_PER_MINUTE` and `ESM_WRITES_PER_MINUTE` consistently across replicas. A 429 response
includes a `Retry-After` delay in seconds.

When creating a request or posting a comment, generate one random `Idempotency-Key` per submission.
Reuse it for unchanged retries within 24 hours, including after losing a response. The portal does
this while the form stays open. See [supported operations](spec/09-api-surface.md#traffic-and-retries).

## Correct a case link or attachment

An administrator in the owning department can select **Remove link** on the originating
case or **Detach** beside an asset and confirm the change. Removing a link requires access
to the other case beyond its tasks. A hold on either case protects the link. A hold also
protects that case's attachments. Both cases and the asset register remain intact.

## Notifications

Open **Notifications** in the top bar to see case updates, public comments and work waiting for your team.
Select a case number to open the case. **Mark as read** updates your count alone. Use **Refresh** to get
new arrivals. Notifications start when the inbox migration is applied.

## Email conversations

A trusted mail gateway can post raw messages for provisioned senders and collect replies. Use a dedicated
gateway subject with `svc=true`, `access=write` and one tenant. The gateway verifies the sender and chooses
the catalogue item from the destination address. It also sends the queued replies and acknowledges delivery.

On an email case, an agent can select **Email this comment to the requester** when adding a public comment.
The gateway must be running for delivery. Cases created through the older parsed-mail endpoint have no
email thread. See the [gateway API](spec/09-api-surface.md#email-gateway) for the request and delivery contract.

## Backup and recovery

Run `make test-recovery` for a two-tenant PostgreSQL restore drill with synthetic data.
The [operator guide](RECOVERY.md) covers `scripts/esm-db backup`, isolated restore,
high availability and failover. Keep all archives outside the repository on encrypted storage.

## Test

```sh
make test
```

The service tests include the restore drill. The Makefile uses PostgreSQL 19 clients inside
the Podman test container. When running Cargo directly with `--include-ignored`, put the
same client tools on PATH and configure libpq (`PGHOST`, `PGPORT`, `PGUSER` and a password
file) for the same test server as `AXA_TEST_DB_URL`.

## Layout

| Path | What |
| --- | --- |
| [`spec/`](spec/index.md) | Specification (start here) |
| `enterprise-service-management-service-with-rust/` | API, jobs, migrations; `domain/` pure rules |
| `enterprise-service-management-ui-with-svelte/` | Web UI |
| `agents/` | Guidance for AI agents |

## Licence

Any of MIT, Apache-2.0, BSD-3-Clause, GPL-2.0-only, GPL-3.0-only, OGL-UK-3.0 or CC-BY-SA-4.0, or ask about custom
terms. See [LICENSE.md](LICENSE.md). [Security](SECURITY.md) · [Changelog](CHANGELOG.md).
