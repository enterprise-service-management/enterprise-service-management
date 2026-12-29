## 8. Architecture

```text
browser → SvelteKit UI (BFF, holds the session) → Axum service → PostgreSQL 19
                 ↓ sign-on
  authentication service, or an OpenID Connect provider
mail gateway ─┐                                          ↓
Slack ────────┴→ service channels                     webhooks → ERP, CRM, HCM
identity provider → SCIM
```

- **8.1** `domain/` holds pure rules and depends on no web framework or database.
- **8.2** The service uses `axa` (configuration, middleware, health, PASETO guard and policy;
  `src/auth.rs` adds the OpenID Connect verifier beside it) and plain `sqlx`, no ORM.
- **8.3** Every 30 seconds, the service checks SLAs, delivers webhooks, enforces case retention
  and removes expired rate counters and retry records. Events are written in the same transaction
  as the change.
- **8.4** AI is a later, replaceable component: today's assistant is lexical and runs with no model or external call.
- **8.5 Deployment & live updates.** The current deployment is a tight two-container Podman Compose unit
  (Rust Axum service + SvelteKit BFF, backed by PostgreSQL 19) so access tokens never reach the browser.
  Planned enhancements keep PostgreSQL as the only shared backing store: Server-Sent Events (SSE) backed
  by PostgreSQL `LISTEN/NOTIFY` or short leases for live queue updates and privacy-safe agent collision
  warnings (no WebSocket/Redis infrastructure required), and optional built-in Microsoft Graph / IMAP+SMTP
  mail workers reusing the existing MIME threading core.
