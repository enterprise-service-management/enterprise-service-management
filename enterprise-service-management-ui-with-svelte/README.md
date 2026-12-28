# Enterprise Service Management: web UI

SvelteKit 3 and Svelte 5 front-end for the
[service](../enterprise-service-management-service-with-rust). It has a service portal with an assistant, a
catalogue with dynamic request forms, cases, tasks and approvals, knowledge, insight, document field extraction,
administration (departments, a no-code workflow builder, catalogue items, SLA policies) and the audit log.

**Language:** this first version is English only (`en-001`). There is no translation layer yet.

## Run

Needs Node 26 and pnpm (version in `package.json`).

```bash
pnpm install
ESM_API_URL=http://localhost:1241 pnpm dev     # http://localhost:5173
```

## Sign in

There is no authentication service yet. Paste a PASETO token for audience `enterprise-service-management` on
`/signin`. For development only, the service's `examples/dev_token.rs` prints a key set and tokens. The UI checks
the token with `GET /api/me` and keeps it in an `httpOnly`, `SameSite=Lax` cookie (`__Host-esm_session` and
`Secure` over HTTPS). Sign out clears the cookie; it does not revoke the token.

## Checks

```bash
pnpm run lint && pnpm run check && pnpm test && pnpm run build
PW_PORT=4193 pnpm run test:e2e   # builds, then runs against a stub service on PW_PORT+1
```

The browser tests need Chromium for Playwright (`pnpm exec playwright install chromium`). They do not run against the
real service.

## Deploy

`Containerfile` (Podman, build context this directory). Set `ESM_API_URL`. Behind a TLS proxy send
`x-forwarded-proto: https`; `container-server.mjs` assumes `http` without it.
