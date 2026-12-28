# Enterprise Service Management

One front door for requests to HR, finance, legal, facilities and IT: a service catalogue, cases, cross-department
workflows with approvals, SLAs, self-service answers, a tamper-evident audit log and analytics. Multi-tenant.

**Version 0.1.0, unreleased.** Not production ready. [What is and is not built](spec/14-implementation-status.md).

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

## Test

```sh
make test
```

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
