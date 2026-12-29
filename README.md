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
