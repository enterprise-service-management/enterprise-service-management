## 15. Roadmap and sources of ideas

Ideas only; no code, schemas or wording were taken. Several of these projects are GPL or AGPL, so implement from
this specification, never from their source.

**Commercial comparison** ([Pink Elephant](https://pinkelephant.co.uk/technology/itsm-platform-comparison/), a
reseller and consultancy, so vendor-influenced): ITIL practices, ESM readiness, contact centre (live chat, virtual
agent, telephony), included AI with the customer's own model tenant for data residency, standard integrations.

**Open source** (their documentation and feature pages):

| Idea | Seen in | Here |
| --- | --- | --- |
| Conditional form questions | GLPI | Built |
| Approval bound to what was approved | FreeITSM | Built (content is fixed) |
| Starter packs per department | Request Tracker | Built (`GET`/`POST /api/starter-packs` for IT, HR, Facilities, Finance, Legal/FOI) |
| View-only referral to another department | osTicket | Partly: task-only view |
| "Why can this person see this?" inspector | Request Tracker | Built (case visibility rules and active approval cover; no directory group lookup) |
| Starter, mover and leaver packs with access removal | FreeITSM | Built (HR SML starter pack & cross-department workflows) |
| Delegation and substitute chains | Zammad | Built for direct approval cover (`tasks/cover`); no multi-hop substitute chains |
| Triggers, schedules and agent macros | Zammad | Built (`/api/macros`, `/api/runbooks`, `/api/schedules` + background worker) |
| Collision warnings, merge and split | FreeScout, osTicket | Built (presence/SSE collision warnings, `POST /api/cases/{id}/subcases`, `POST /api/cases/{id}/merge`) |
| Contract, licence and right-to-work expiry register | GLPI, iTop | Built (one-off expiry & recurring triggers via `/api/schedules`) |
| Recurring work | GLPI | Built (`/api/schedules` & `/admin/schedules`) |
| Room and equipment booking | GLPI | Out of scope (§2) |
| Major incident mode and status page | FreeITSM | Built (`major_incident`, child broadcast, PIR initiation, `/api/status-notices` & portal banner) |
| Impact analysis over assets and services | iTop | Built (visible cases per asset + acyclic asset dependency graph `/api/assets/{id}/dependencies`; full CMDB out of scope) |
| Satisfaction surveys with small-group suppression | GLPI | Built (1–5 requester rating on resolved/closed cases; suppressed below 5 responses; low-CSAT webhook) |
| Test-to-production configuration promotion | GLPI | Built (`GET /api/config/export`, `POST /api/config/import` with `dry_run` preview; excludes cases/PII/secrets) |
| Live chat, virtual agent, telephony | commercial comparison | Partly: conversational chat handoff (`POST /api/channels/chat/handoff` + portal widget); live telephony/contact-centre out of scope |
| Customer's own AI tenant for data residency | commercial comparison | Built (opt-in default-off `/api/ai/policy`, OpenAI-compatible adapter, guardrailed actions, `/admin/ai`; OQ-3) |
| Statutory multilingual content parity, Active Offer routing & parity analytics | public-sector statutory requirements | Built (`/api/languages`, paired bilingual KB & catalogue items with `translation_stale`, SCIM Active Offer routing, `k >= 5` parity analytics; OQ-7) |
| Federated cross-entity ticket & change brokering (preserving forced tenant RLS) | multi-entity public-sector & enterprise | Built (`/api/federation/*` + SSRF-safe background HTTP push worker; OQ-6) |
| Operational safety & hazard risk scoring in Change and Major Incident workflows | healthcare, utilities & critical infrastructure | Built (`PUT /api/cases/{id}/hazard` with critical resolution-note gate) |
| Site/building hierarchy, maintenance windows & access clearances on assets | facilities & field operations | Built (`site`, `building`, `maintenance_window`, `access_clearance`, `maintenance_mode` + `/api/assets/sync`) |
| Shared-services & statutory templates (HR SML, Facilities & Estates, FOI/complaints) | public-sector shared services | Built (`/api/starter-packs`) |
| Sovereign deployment kits & procurement packs (DPIA, ISO 27001, Cyber Essentials Plus) | public-sector procurement | Built in-repo (`deploy/podman/`, `deploy/quadlet/`, `deploy/helm/esm/`, `docs/assurance/`, `docs/governance.md`) |
| Keyboard-first agent console (`Cmd+K` palette, inline triage) & SSE live queue / collision presence | SvelteKit + Lily + Postgres SSE | Built (`CommandPalette.svelte`, `/cases` inline triage & Kanban board, presence & SSE stream) |
| PostgreSQL `tsvector` bilingual search & optional local duplicate detection | PostgreSQL native search | Built (`GET /api/search`, `POST /api/cases/triage`, opt-in local semantic cosine dedup `GET`/`PUT /api/settings/semantic`) |
| Built-in Microsoft Graph mail worker & Entra ID / SCIM department/manager sync | zero-friction shared-services onboarding | Built (opt-in `src/mail_worker.rs` Graph poller/sender, SCIM 2.0 metadata mapping, `deploy/identity/` packs; IMAP/SMTP adapter unbuilt) |
