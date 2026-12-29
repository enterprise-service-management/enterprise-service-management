# API Security Architecture Pack

Concise architecture reference for security architects and procurement assessors reviewing ESM.

## 1. Trust Boundaries

```text
Browser (no bearer tokens; __Host-mxi_* httpOnly Secure SameSite=Lax cookies only)
   │  HTTPS + strict CSP + security headers
   ▼
SvelteKit BFF (/api/proxy/*)
   │  • Drops browser Authorization, Cookie, and X-Forwarded-* headers
   │  • Refuses cross-site writes and paths outside /api/* (blocks /api/channels and /scim/*)
   │  • Enforces 2 MB request body limit
   │  • Injects verified server-side bearer token
   ▼
Rust Axum Service (/api/*, /scim/v2/*)
   │  • Verifies PASETO and/or OIDC JWT (fail-closed on startup if misconfigured)
   │  • Enforces per-tenant, per-subject rate windows (429 + Retry-After)
   │  • Opens a PostgreSQL transaction via db::begin (SET LOCAL esm.tenant = ...)
   ▼
PostgreSQL 19 (esm_app role — non-superuser, non-BYPASSRLS)
   • ENABLE + FORCE ROW LEVEL SECURITY on all tenant tables
   • Hash-chained audit_log written in the same ACID transaction as every mutation
```

## 2. Authentication & Session Model

- **Human users**: Emailed magic link, optional federated SSO, or direct OpenID Connect with PKCE.
- **Machine peers**: Dedicated `svc` claim for mail gateways; HMAC-SHA256 timestamped signature
  verification for Slack intake (`POST /api/channels/slack/command`).
- **Session cookies**: `__Host-mxi_*` prefix (`Secure`, `HttpOnly`, `SameSite=Lax`, `Path=/`).
- **Fail-closed guarantees**: Missing or half-configured token verifiers prevent service startup.
  Sign-on outages return `503` rather than silently clearing sessions.

## 3. Contract & Verification

- OpenAPI 3.1 specification is checked in at `enterprise-service-management-service-with-rust/openapi.json`
  and verified against the live Axum route table on every `make test` run (`tests/openapi.rs`).
- Every case read/write path passes through `load()` in `src/routes/cases.rs`; unseen cases
  always return `404` to prevent existence oracles.
- Full-text search (`GET /api/search`) excludes task-only restricted cases from subject matching
  to prevent keyword-probing oracles.
