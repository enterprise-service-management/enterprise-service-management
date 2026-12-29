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
- **8.3** Jobs run in the service process every 30 seconds: the SLA sweep, webhook outbox and case retention sweep. Events are written in
  the same transaction as the change.
- **8.4** AI is a later, replaceable component: today's assistant is lexical and runs with no model or external call.
