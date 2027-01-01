# Tasks

Remaining after release 0.2.0 (2027-01-01). Feature work is in [spec §13](spec/13-tasks.md).

## After 0.2.0

From the [code audit](docs/audits/2026-12-31.md) and the release. "Not verified", below, still applies.

### Release follow-up

- [ ] Work out which of the audit's security faults are in 0.1.0, publish an advisory for them, and decide whether to
  yank the 0.1.0 crates.
- [ ] Create 0.2.0 release pages on GitLab and Codefloe (they have the tag only).
- [ ] Deploy. No target has been chosen.

### Fixed only in part

- [ ] Send a MIME reply through live Microsoft Graph (P0-8).
- [ ] Decide whether mail without a DMARC pass, including mail within one organisation, needs an opt-in.
- [ ] Check the Entra ID guide against Entra ID (P1-3), including whether a long-lived SCIM provisioning token can work
  when only signed tokens are accepted.
- [ ] Test the failed case creation rollback through Slack and Teams; only MCP is tested (P1-7).
- [ ] Decide whether the model should write action proposals (P1-20). The documents say it does not.

Search speed (P1-18) and matching by meaning (P1-17) are listed under the search enhancements below.

### Not tested or not built

- [ ] Automated tests for the data backfills in the `20261231…` migrations, and an upgrade from 0.1.0 with data.
- [ ] Run the Quadlet and Helm kits on systemd and Kubernetes behind a real proxy. The chart does not run migrations and
  runs one UI replica.
- [ ] Share the request limit between replicas; each counts in its own memory.
- [ ] Switch a refused schedule back on; today it is deleted and created again.
- [ ] Let browser tests repeat in parallel; they share one mock service.

## Handoff — 2026-12-30

All ten items in [§13](spec/13-tasks.md), the in-repo small gaps, and the full in-repo buildable
backlog of shared-services / HaloITSM / SuperOps / Core ESM / public-sector differentiators are
implemented and tested:
- `Cmd+K` / `Ctrl+K` command palette (`CommandPalette.svelte`), inline case triage and accessible `Table` | `Board` Kanban status view on `/cases`, split-pane bilingual KB & live catalogue preview editors, and privacy-safe agent collision presence & SSE stream (`GET`/`POST /api/cases/{id}/presence`, `GET /api/cases/{id}/events`)
- Department-owned agent macros (`/api/macros`, `/admin/macros`), reusable operational runbooks (`GET`/`POST /api/runbooks`, `DELETE /api/runbooks/{id}`, `POST /api/cases/{id}/runbooks/{key}/apply`), and atomic resolve with `resolution_note`
- Major incident mode (`major_incident`) with linked child-case broadcast updates (`POST /api/cases/{id}/broadcast`), independent sub-case spawning (`POST /api/cases/{id}/subcases`), atomic same-department duplicate case merge (`POST /api/cases/{id}/merge`), opt-in Post-Incident Review initiation (`POST /api/cases/{id}/pir`), and opt-in public service-status / outage advisories (`GET`/`POST`/`DELETE /api/status-notices` + `/` portal banner)
- Known Error Database (KEDB) workarounds (`PUT /api/cases/{id}/workaround`, surfaced automatically as `linked_known_errors` on visible linked cases) and Problem bulk broadcast/resolve
- Change Calendar scheduling (`PUT /api/cases/{id}/schedule` with `change_type` `standard`/`normal`/`emergency` and `planned_start`/`planned_end`), tenant change-freeze/blackout windows (`GET`/`POST`/`DELETE /api/change-freezes`), shared-asset/freeze conflict detection, and `GET /api/changes/calendar`
- Built-in department starter packs (`GET /api/starter-packs`, `POST /api/starter-packs/{key}/apply`) for IT, HR (SML onboarding/leavers), Facilities & Estates, Finance, and Legal/FOI
- Scheduled recurring service requests & expiry triggers (`GET`/`POST /api/schedules`, `DELETE /api/schedules/{id}`, `POST /api/schedules/run`, `/admin/schedules` UI, background `FOR UPDATE SKIP LOCKED` sweep)
- Multi-level conditional & N-of-M quorum approval policies (`approvers` pool & `quorum` on approval steps, `task_votes` under forced RLS, workflow builder and case UI support)
- Operational safety & hazard risk scoring (`PUT /api/cases/{id}/hazard`) with critical resolution-note gate
- Knowledge article feedback (`POST /api/knowledge/{id}/feedback`), review-due dates, stale review queue (`?stale=true`), point-of-resolution draft KB capture (`POST /api/cases/{id}/draft-article`), and interactive guided troubleshooting decision-tree flows (`GET`/`POST /api/flows`, `DELETE /api/flows/{id}`, runner on `/knowledge`, visual editor on `/admin/flows`)
- Tenant-isolated case and knowledge attachments (`GET`/`POST /api/cases/{id}/attachments`, `GET`/`POST /api/knowledge/{id}/attachments`, `GET`/`DELETE /api/attachments/{id}`) with fail-closed MIME allow-list, magic-byte sniffing, EICAR check + optional ClamAV `INSTREAM` TCP scanner (`ESM_CLAMAV_ADDR`), cascade deletion on case erasure, DSAR metadata export, and BFF safe-header relay
- Staff document upload extraction (`POST /api/documents/extract/upload` supporting `.txt`, `.csv`, pure-Rust PDF text streams via `domain::extract::extract_pdf_text`, optional SSRF-safe `ESM_OCR_URL` sidecar, plus file-upload form on `/documents`)
- Facilities & field-equipment asset fields (`site`, `building`, `maintenance_window`, `access_clearance`), `maintenance_mode` flag, register filters (`?kind=&site=&maintenance=` + `/admin/assets` filter bar), idempotent inbound MDM/RMM sync (`POST /api/assets/sync`), and acyclic asset-to-asset dependency impact graph (`GET`/`POST`/`DELETE /api/assets/{id}/dependencies` + `/admin/assets` panel)
- Tenant-level fallback default SLA policies (`GET`/`PUT /api/sla-policies/defaults`), low-CSAT (`<= 2`) ids-only `case.satisfaction.low` webhook event, Operational Level Agreements (`GET`/`PUT /api/ola-policies`, `tasks.ola_due_at`), time-series analytics trends (`GET /api/analytics/trends`), cross-department task handoff latency, and audited CSV/JSON exports (`GET /api/analytics/export`)
- PostgreSQL `tsvector` full-text search that reads the tenant's rows (`GET /api/search`), local-first similar-case/triage suggestions (`POST /api/cases/triage`, zero external LLM), and opt-in similar-wording duplicate-ticket detection, which compares words and not meaning (`GET`/`PUT /api/settings/semantic`, `domain::semantic` 128-dim cosine vectors on `cases.semantic_vector`) under forced RLS with restricted-case oracle protection
- Opt-in tenant-owned AI/LLM policy, OpenAI-compatible adapter, and action proposals that a person writes and a person approves (the model proposes nothing; `GET`/`PUT /api/ai/policy`, `POST /api/cases/{id}/ai/assist`, `GET`/`POST /api/cases/{id}/ai/actions`, `POST /api/cases/{id}/ai/actions/{action_id}/decide`, OQ-3, default off, restricted-case exclusion unless explicitly opted in, sealed API keys covered by rotation)
- Statutory multilingual parity support (`GET`/`PUT /api/languages`, paired bilingual fields & automatic `translation_stale` on both KB articles and service catalogue items with `/admin/catalogue` & `/knowledge` editors and bilingual FTS, Active Offer language-skill auto-routing via SCIM 2.0 metadata, `k >= 5` suppressed `GET /api/analytics/language-parity`, and deterministic bilingual `en`/`cy`/`fr` thank-you detection on resolved email threads)
- Multi-channel intake & collaboration: Slack (`create`/`status`/suggestions), Microsoft Teams outgoing webhook Adaptive Cards (`POST /api/channels/teams/command`), built-in opt-in Microsoft Graph mail polling & reply worker (`src/mail_worker.rs`), idempotent conversational chat handoff (`POST /api/channels/chat/handoff` + portal widget on `/`), permission-safe `@username` mention notifications (`case.mentioned`), and portal natural-language front-door prefill
- Signed cross-entity federation brokering (`GET`/`POST /api/federation/peers`, `DELETE /api/federation/peers/{id}`, `GET /api/cases/{id}/federation`, `POST /api/cases/{id}/federate`, signed `POST /api/federation/inbound`, `/admin/federation` & case UI, and SSRF-safe background HTTP push worker `jobs::deliver_federation_events`)
- External system-of-record signed outbound connector registry, idempotent run log, `/admin/connectors` UI, and background SSRF-safe HTTP delivery worker (`GET`/`POST`/`DELETE /api/connectors`, `GET /api/cases/{id}/connectors/runs`, `POST /api/cases/{id}/connectors/{key}/run`, `jobs::deliver_connector_runs`)
- Caller-scoped Model Context Protocol (MCP) JSON-RPC 2.0 endpoint (`POST /api/mcp`) with `get_blueprint`, `search_esm`, `list_cases`, `get_case`, `suggest_triage`, and `create_case` preserving forced RLS, `cases::load()`, rate limits, and audit logging
- Audit-chain tail anchor (`GET /api/audit/anchor` + `/audit` UI), restricted-safe audited DSAR export (`GET /api/compliance/dsar/{subject}` + `/audit` UI), declarative test-to-production config promotion (`GET /api/config/export`, `POST /api/config/import` with `dry_run`), optional AES-256-GCM at-rest secret encryption with zero-downtime key rotation (`ESM_SECRET_KEY` / `ESM_SECRET_KEY_FILE`, `ESM_SECRET_KEY_PREVIOUS`, `POST /api/compliance/rotate-secrets` covering webhooks, federation peers, connectors and AI keys), and optional CIDR IP allow-list (`ESM_ADMIN_IP_ALLOWLIST`) for `/scim/*` and sensitive admin/machine endpoints
- Extracted shared SvelteKit BFF package (`axa-sveltekit-bff@0.1.0` published on npm and consumed by ESM UI), adopted `axa 0.33.0` + `axa-test 0.24.0` (replacing `src/oidc.rs`, custom key-fetch/dispatch, raw RLS `begin`, and `_FILE` secret helpers), upgraded to `@lilydesignsystem/themes@0.18.1` + `@lilydesignsystem/svelte-headless@0.27.2` + `@lilydesignsystem/svelte-data-grid@0.13.2` (adopting Lily tokens, `SkipLink`, `ErrorNotice`, and built-in text-size rules), plus procurement & assurance pack (`docs/assurance/`), governance guide (`docs/governance.md`), `sqlx` offline evaluation (`docs/sqlx-query-checking-evaluation.md`), sovereign deployment kits (`deploy/podman/`, `deploy/quadlet/`, `deploy/helm/esm/`), and zero-config enterprise identity & mail packs (`deploy/identity/`).

Apply migrations `20261229000003_protect_associations.sql` through
`20261230000021_ai_policy_and_actions.sql` with the service's `db migrate` before rollout.

`PW_PORT=14593 make test` passed locally with 120 Rust tests (11 unit + 75 integration including
the PostgreSQL restore drill + 2 OpenAPI + 32 domain; the 7 former `oidc::tests` now live in
`axa-oidc-auth`), 142 UI unit tests and 48 Chromium tests
(including narrow-screen `375×812` and axe WCAG 2.2 AA in light and dark modes across all 27
routes). Browser tests used stand-ins; ClamAV, Microsoft Graph, OpenAI-compatible LLM, federation
and connector HTTP workers were tested against local loopback mocks. Live UI-to-service edits,
live external webhook/federation/connector/LLM/OCR/ClamAV/Graph/Slack/Teams relays, live external
MCP clients, live Entra ID / OIDC key rotation, non-Chromium browsers, live Kubernetes/Quadlet
deployments, and a production upgrade remain unverified. No deployment or push was made.

**Remaining open items** are strictly external/release/review work or held-back upstream updates:
- Independent security review (above all sign-on), live Entra ID / SSO / key-rotation / non-Chromium / load & failover tests
- Held-back upstream updates (TypeScript 7, `axum-test` 22, upcoming `@lilydesignsystem/*` releases with `SortableTable` and standalone `preferences.css`), GitHub Dependabot enablement, published container images/packages, and PPM adoption of `axa 0.33.0` / `axa-sveltekit-bff` / Lily compositions.

## Review

- [x] Reviewed the unattended changes from 2026-12-28 (`4ed6e75..v0.1.0`). Fixed unchanged case updates,
  drafts and filters across navigation, and precision of paused SLA deadlines. This was a code review with
  automated tests. The independent sign-on review remains open.
- [ ] Independent security review, above all of sign-on.

## Held-back updates

- [x] `axa` 0.32 and `axa-test` 0.23: superseded by adopting `axa` 0.33.0 and `axa-test` 0.24.0 on 2026-12-30 (workspace `rust-version` is 1.99).
- [x] Rust 1.101.0: the toolchain and builder image use it; the minimum supported version is 1.99.
- [ ] TypeScript 7: `typescript-eslint` does not support it.
- [ ] `axum-test` 22: only a release candidate.

## Repository

- [ ] Turn on Dependabot alerts on GitHub (they are disabled).
- [ ] No container images, documentation site, Homebrew or winget packages are published.

## Not verified

- [ ] Sign-on with Microsoft Entra ID, and the SSO link federated by the authentication service.
- [ ] Token refresh and signing-key rotation against a real provider.
- [ ] Browsers other than Chromium (narrow screens at `375×812` are now tested in Chromium with axe WCAG 2.2 AA).
- [x] Local PostgreSQL backup and restore drill with synthetic data ([guide](RECOVERY.md)).
- [ ] Load, failover and restore from protected backups in a production-like environment.

## Small gaps

- [x] Administrators in the owning department can remove outgoing links and detach assets.
- [x] Edit assets in the register.
- [x] Edit webhook settings.
- [x] Knowledge, assets and ready tasks now have pages. The audit log already accepts `after`.
- [x] Task due times pause while a case waits.
- [ ] Extraction into axa and Lily: [candidates](spec/extraction-candidates.md) (SvelteKit BFF extracted as `axa-sveltekit-bff@0.1.0`, Rust `axa 0.33.0` primitives adopted in ESM, and published Lily `0.18.1`/`0.27.2`/`0.13.2` improvements adopted in ESM; awaiting next `@lilydesignsystem/*` npm releases for `SortableTable` and standalone `preferences.css`, plus PPM adoption).

## Ideas from HaloITSM ([assessment](spec/lessons/halo/index.md))

*Keep CRM/Sales, Marketing/Sequences, PSA Billing/Finance, Stock/POs, Project Management, and agent/agentless Network Discovery out of scope (§2); adopt high-leverage ITSM/ESM and safe AI-interoperability patterns.*
- [x] Halo-inspired case workspace with Lily components (breadcrumb, pill toolbar, chevron
  stage stepper, section bar, avatar activity cards — keeping ESM's top nav bar with no sidebar).
- [x] Quick kind/work queue filters on `/cases` (`My Work`, `Incidents`, `Requests`, `Problems`,
  `Changes`) without adding a sidebar.
- [x] Department starter packs (HR, IT, Facilities, Finance, Legal) to counter initial admin
  setup complexity.
- [x] Major incident mode with child-incident linking and broadcast updates.
- [x] Agent macros / canned responses and one-click resolve with resolution note.
- [x] Known Error Database (KEDB) workaround field on `problem` cases (`PUT /api/cases/{id}/workaround`, surfaced automatically as `linked_known_errors` on visible linked incidents) plus opt-in bulk broadcast/resolve via `POST /api/cases/{id}/broadcast` on `problem` cases, with KEDB & linked-workaround panels on `/cases/[id]`.
- [x] Change Calendar API (`GET /api/changes/calendar`), `change_type` (`standard`/`normal`/`emergency`), `planned_start`/`planned_end` windows (`PUT /api/cases/{id}/schedule`), tenant change-freeze/blackout periods (`GET`/`POST`/`DELETE /api/change-freezes`), concurrent shared-asset & freeze conflict detection, `/changes` calendar UI, and change schedule panel on `/cases/[id]`.
- [x] Opt-in Post-Incident Review (PIR) auto-initiation (`POST /api/cases/{id}/pir` on resolved/closed major incidents spawning a linked PIR/problem case and/or attaching a PIR checklist runbook in one audited transaction, with UI panel on `/cases/[id]`).
- [x] Point-of-resolution Knowledge Capture (`POST /api/cases/{id}/draft-article` creating an unpublished draft in the owning department from the latest public resolution note, excluding internal notes, with one-click button on `/cases/[id]`).
- [x] Deterministic bilingual (`en`/`cy`/`fr`) "Thank You" detection in `domain/src/email.rs` and `cases::mail_case` so brief gratitude replies on resolved email threads log a comment without reopening the case, while substantive follow-ups reopen it to `in_progress` (no live mail gateway tested).
- [x] Permission-safe internal `@mention` notifications inside agent case comments (`case.mentioned` inbox entry, gated by `inbox_for` department membership so unpermitted users never learn restricted cases exist, with colleague `@mention` quick-insert picker on `/cases/[id]`).
- [x] Opt-in public Service Status / Outage advisory banner (`GET`/`POST /api/status-notices`, `DELETE /api/status-notices/{id}`, `/admin/status` publishing screen, and accessible banner on `/` self-service portal — explicitly published advisories only, never auto-exposing internal or restricted case subjects).
- [x] Caller-scoped tenant Blueprint (`get_blueprint` MCP tool returning permitted departments, active catalogue schemas, languages and workflow keys under forced RLS) paired with ESM's native `POST /api/mcp` server.
- [x] Opt-in, tenant-controlled AI insights (`GET`/`PUT /api/ai/policy`, `POST /api/cases/{id}/ai/assist` for `triage`/`summary`/`draft_reply`/`draft_kb`, default off, restricted cases excluded unless explicitly opted in, internal notes never sent, `/admin/ai` policy UI, and `/cases/[id]` AI assist & action approval panel; tested against a mock OpenAI-compatible server — live external LLM provider untested, OQ-3).

## Ideas from SuperOps ([assessment](spec/lessons/superops/index.md))

*Keep RMM/MDM, endpoint patching/scripting, remote desktop, and PSA billing/invoicing out of scope (§2); adopt service-desk ergonomics and safe integration patterns.*
- [x] Tenant-level fallback default SLA policy (`GET`/`PUT /api/sla-policies/defaults`, applied automatically in `set_targets`, `resume` and escalation, with admin UI editor on `/admin/sla`).
- [x] Accessible Kanban board view toggle (`Table` | `Board` by status) on `/cases` without adding a sidebar (tested in Chromium desktop and `375×812` mobile viewports with axe WCAG 2.2 AA).
- [x] Reusable agent runbooks (`GET`/`POST /api/runbooks`, `DELETE /api/runbooks/{id}`, `POST /api/cases/{id}/runbooks/{key}/apply` with checklist steps, dependencies, approval gates, audit trails, `/admin/runbooks` authoring UI, and case apply panel).
- [x] Low-CSAT (`<= 2`) escalation hook (publishes ids-only `case.satisfaction.low` webhook event without exposing individual scores in webhooks, audit logs, or analytics).
- [x] Opt-in MCP (Model Context Protocol) JSON-RPC 2.0 endpoint (`POST /api/mcp`) with caller bearer-token auth (`initialize`, `tools/list`, `get_blueprint`, `search_esm`, `list_cases`, `get_case`, `suggest_triage`, `create_case` — strictly preserving forced RLS, restricted-case `404`s, rate limits and audit logging; live external MCP client untested).
- [x] Local-first similar-case & solution suggestions (`POST /api/cases/triage`, PostgreSQL `tsvector` over visible cases under forced RLS, zero external LLM call, never leaking restricted cases or internal notes, with collapsible panel on `/cases/[id]`).
- [x] Asset `maintenance_mode` flag, register filters (`?kind=&site=&maintenance=`, `/admin/assets` filter bar) and inbound Intune / RMM asset-sync endpoint (`POST /api/assets/sync`, admin or `svc` machine peer, idempotent upsert preserving UUIDs and case attachments; live external MDM sync untested).
- [x] Optional CIDR IP allow-list (`ESM_ADMIN_IP_ALLOWLIST`, IPv4/IPv6 CIDRs, fail-closed on invalid entries) for `/scim/*` and sensitive admin/machine endpoints (keeping 2FA/password policies in the enterprise IdP; live reverse-proxy testing pending).

## Core ESM capabilities backlog

Mapped against the seven core ESM capability pillars (extending ITSM across HR, finance,
facilities, legal and IT).

### Unified portals & multi-channel intake
*Built: web portal, parsed/raw email gateway with threading and replies, Slack slash command suggestions.*
- [x] Microsoft Teams intake webhook and Adaptive Card response (`POST /api/channels/teams/command`, HMAC-SHA256 verified, supporting `create`, `status` and suggestions; live Teams tenant untested).
- [x] Slack case creation (`create <catalogue_key> <subject>`) and requester-scoped status-check (`status <number>`) commands alongside lexical suggestions (live Slack workspace untested).
- [x] Natural-language "front door" request routing: suggest and pre-fill the matching catalogue item's subject and description from a free-text description on `/`.
- [x] Conversational intake handoff to a case (`POST /api/channels/chat/handoff`, idempotent multi-turn transcript -> `chat` channel case, with portal handoff widget on `/`).

### Service catalogs & structured routing
*Built: unified active/inactive catalogue, conditional forms, first-match routing rules, four record kinds, approval chains with named approvers and cover.*
- [x] Multi-level / chained approval policies (conditional `depends_on`/`when` chains plus N-of-M `quorum` & `approvers` pool on approval workflow steps, backed by `task_votes`, with workflow builder and case UI support).
- [x] Department starter packs (HR, finance, facilities, legal, IT) with pre-built forms, routing rules and workflows.
- [x] Scheduled/recurring service requests and contract/licence/right-to-work expiry triggers (`GET`/`POST /api/schedules`, `DELETE /api/schedules/{id}`, `POST /api/schedules/run`, background worker, and `/admin/schedules` UI).

### Cross-departmental workflow automation
*Built: versioned cross-department DAG workflows with conditions, dependencies, pauseable task deadlines, signed outbound webhooks and SCIM user provisioning.*
- [x] Starter, mover and leaver (SML) orchestration packs coordinating HR, identity provisioning, hardware assets and facilities access removal.
- [x] External system-of-record connectors (HRIS, ERP, CRM, IdP, iPaaS) registry, signed idempotent run log, `/admin/connectors` UI, and SSRF-safe background HTTP delivery worker (`jobs::deliver_connector_runs`, `FOR UPDATE SKIP LOCKED`, exponential backoff, HMAC-SHA256 headers, ids-only audit; live external HRIS/ERP/iPaaS delivery untested, OQ-4).
- [x] Sub-case / child-request spawning for complex multi-team requests that need independent lifecycles or SLAs.

### Knowledge management & self-service
*Built: department-authored knowledge articles with editing and publish/unpublish controls, lexical deflection with feedback tracking.*
- [x] Guided troubleshooting / interactive decision-tree self-service flows (`GET`/`POST /api/flows`, `DELETE /api/flows/{id}`, interactive runner on `/knowledge`, and `/admin/flows` visual flow editor).
- [x] Article feedback ("did this article help?"), review-date reminders and stale-article queues for department authors.
- [x] Attachment support for knowledge articles and cases (`GET`/`POST /api/cases/{id}/attachments`, `GET`/`POST /api/knowledge/{id}/attachments`, `GET`/`DELETE /api/attachments/{id}`, fail-closed MIME allow-list & magic-byte validation, EICAR check + optional ClamAV `INSTREAM` TCP hook `ESM_CLAMAV_ADDR`, cascade deletion on case erasure, DSAR metadata export, and Attachments panel on `/cases/[id]`; live ClamAV daemon untested).

### AI-powered triage, deflection & execution
*Built: lexical assistant (no model call), regex-based document field extraction over pasted text.*
- [x] Pluggable, tenant-owned LLM policy and OpenAI-compatible adapter (`GET`/`PUT /api/ai/policy`, OQ-3, default off, sealed API key with zero-downtime rotation, strictly excluding restricted cases unless `allow_restricted` is explicitly enabled).
- [x] AI-assisted triage, summaries, reply drafting and KB drafting (`POST /api/cases/{id}/ai/assist` paired with local-first `POST /api/cases/triage` and opt-in similar-wording duplicates; tested against a local mock OpenAI-compatible server — live external LLM providers untested).
- [x] Document upload + field extraction for invoices and HR forms (`POST /api/documents/extract/upload` supporting `.txt`, `.csv`, pure-Rust text-stream `.pdf`, and optional SSRF-safe `ESM_OCR_URL` sidecar fallback for scanned PDFs/images, plus file upload form on `/documents`; live external OCR sidecar untested).
- [ ] AI-proposed actions: nothing turns model output into a proposal, and no limit counts model calls.
- [x] Guardrailed action proposals, written by a person or API client (`GET`/`POST /api/cases/{id}/ai/actions`, `POST /api/cases/{id}/ai/actions/{action_id}/decide` enforcing deterministic tool allow-lists, daily caps, caller-permission & restricted-department gates, human-in-the-loop approval execution, ids-only audit logging, and approval panel on `/cases/[id]`).

### SLAs, governance & compliance
*Built: business-calendar SLAs with holidays and wait pausing, forced tenant RLS, restricted departments, case access inspector, hash-chained audit log, legal holds, opt-in retention/erasure, asset register with retirement and visible-case impact.*
- [x] Operational Level Agreements (OLAs) tracking internal handoff targets per task department alongside employee-facing SLAs.
- [x] Lightweight service-to-asset dependency relationships for multi-asset impact analysis (keeping a full CMDB out of scope, §2).
- [x] External audit-chain hash anchoring checkpoint (`GET /api/audit/anchor`, §12) and subject-access export (`GET /api/compliance/dsar/{subject}`) tooling.
- [x] Encrypted storage and zero-downtime key rotation for webhook, federation, and connector signing secrets (`ESM_SECRET_KEY` / `ESM_SECRET_KEY_FILE` + `ESM_SECRET_KEY_PREVIOUS`, AES-256-GCM with tenant-bound AAD, `POST /api/compliance/rotate-secrets`; optional case field-level encryption remains open, §12).

### Analytics & continuous improvement
*Built: per-department summary (totals, open, breaches, median/p90 resolve time, small-group-suppressed satisfaction), assistant deflection counts and status directly-follows process map.*
- [x] Time-series trend dashboards (weekly/monthly intake volume, backlog aging, SLA adherence, deflection rate and cycle time trends) with date-range filters.
- [x] Cross-department handoff latency and task-level bottleneck reporting (time-to-productivity for multi-team workflows like onboarding).
- [x] Role-based summary views (executive compliance overview vs. department-lead queue/workload view) and CSV/JSON export with restricted-department suppression.

## Public-sector & regulated enterprise differentiators

Strategic capabilities to outcompete commercial per-agent ITSM tools in regulated,
multi-entity and bilingual environments (see [§1](spec/01-purpose-and-vision.md),
[§12](spec/12-compliance.md), [§15](spec/15-roadmap.md) and [HaloITSM lessons](spec/lessons/halo/index.md)).

### 1. Statutory multilingual parity by design
- [x] Tenant-configurable official language pairs (e.g. `en`/`cy`, `en`/`fr`, OQ-7) with paired-language fields and automatic `translation_stale` detection on both knowledge articles and service catalogue items (including bilingual FTS indexing and `/admin/catalogue` & `/knowledge` split-pane editors).
- [x] Language-skill routing ("Active Offer"): store agent language flags via SCIM/directory and route secondary-language requests (or user preference) to qualified agents without breaching SLA clocks.
- [x] Audit-ready language parity analytics: response and resolution time parity metrics by language (`GET /api/analytics/language-parity`) with small-group suppression (`k >= 5`).

### 2. Federated multi-entity architecture
- [x] Cross-entity ticket and change brokering protocol (signed, idempotent, opt-in allow-list between sovereign tenants or separate ESM instances — never weakening forced PostgreSQL RLS, OQ-6), excluding restricted internal notes by default (`GET`/`POST /api/federation/peers`, `POST /api/cases/{id}/federate`, `POST /api/federation/inbound`, `/admin/federation` & case brokering UI, and SSRF-safe background HTTP push worker `jobs::deliver_federation_events`; live multi-instance delivery untested).
- [x] Zero-config enterprise directory & identity packs in-repo ([deploy/identity/](deploy/identity/README.md): Entra ID OIDC+SCIM mapping pack, Keycloak realm template, and centralised mail gateway relay pack; untested against live external providers).

### 3. Operational safety & non-IT enterprise workflows
- [x] Built-in operational safety & hazard risk scoring (likelihood × severity / clinical or safety impact gates) embedded in Change Management and Major Incident workflows.
- [x] Facilities & field-equipment extensions on the asset register: site/building hierarchy, maintenance windows and physical access clearance checks before dispatch (keeping a full CMDB out of scope, §2).
- [x] Ready-to-run shared-services ESM templates: HR onboarding/leavers, identity access, Facilities & Estates maintenance, and Freedom of Information (FOI) / statutory complaint tracking built on the business-day + holiday SLA calendar.

### 4. Open-source public-sector economics & procurement readiness
- [x] Sovereign deployment kits in-repo: Podman Compose ([deploy/podman/](deploy/podman/README.md)), Podman systemd Quadlet ([deploy/quadlet/](deploy/quadlet/README.md)), and Kubernetes Helm chart ([deploy/helm/esm/](deploy/helm/esm/README.md)); published container images and live cluster/systemd tests still pending.
- [x] Pre-completed procurement & assurance pack in-repo: draft DPIA template ([docs/assurance/dpia-template.md](docs/assurance/dpia-template.md)), ISO 27001 / Cyber Essentials Plus control mapping ([docs/assurance/iso27001-cyber-essentials.md](docs/assurance/iso27001-cyber-essentials.md)), and API security architecture pack ([docs/assurance/api-security.md](docs/assurance/api-security.md)).
- [x] Collaborative public-good governance docs ([docs/governance.md](docs/governance.md): roadmap co-ownership, support/integration SLA model, keeping zero per-agent licensing friction under the existing multi-licence).

## Shared-services IT wedge & architecture enhancements

Concrete 90-day MVP focus for a central shared-services IT desk, building on ESM's existing
SvelteKit + Rust (Axum/SQLx) + PostgreSQL 19 stack (see [§8](spec/08-architecture.md) and
[§10](spec/10-persistence.md)).

### Keyboard-first agent console & live updates (no WebSockets / no Redis)
- [x] `Cmd+K` / `Ctrl+K` command palette (using Lily's `Command` component) for instant jump to cases, queues, catalogue items and actions.
- [x] Inline case triage on `/cases` (quick assign, priority and status actions without leaving the queue).
- [x] Server-Sent Events (SSE) endpoint (`GET /api/cases/{id}/events`) and presence heartbeat (`GET`/`POST /api/cases/{id}/presence`) through the BFF for privacy-safe agent collision warnings ("Also active on this case: Agent X (replying)", sending only opaque presence after `load()` visibility checks — never restricted case content; live multi-browser SSE stream untested).
- [x] Split-pane catalogue and bilingual KB editor with live form preview and "translation stale" flags.

### PostgreSQL-native search, deduplication & query safety
- [x] PostgreSQL `tsvector` bilingual full-text search over catalogue items, knowledge articles and visible cases (replacing in-memory lexical scoring while keeping forced RLS). It reads every row of the tenant: no index can serve it under forced RLS.
- [ ] Indexed search that keeps tenants separated, once search has been measured at volume.
- [ ] Matching by meaning. The web UI shows `semantic_duplicates` as similar wording.
- [x] Opt-in similar-wording duplicate-ticket detection, words not meaning (`GET`/`PUT /api/settings/semantic`, default off, 128-dim deterministic `domain::semantic` word+trigram cosine vectors stored on `cases.semantic_vector` under forced RLS, zero external API calls, surfaced on `POST /api/cases/triage` with restricted-department protection; optional `pgvector` HNSW extension tuning for very large tenants remains future optimization).
- [x] Evaluated `sqlx` offline compile-time query checking (`.sqlx/` cache) alongside the live PostgreSQL 19 integration suite ([docs/sqlx-query-checking-evaluation.md](docs/sqlx-query-checking-evaluation.md): decided to retain dynamic `sqlx` + mandatory forced-RLS live Postgres tests).

### Zero-friction directory, email & federated queue operations
- [x] Federated warm-transfer, co-ownership and parent/child case splitting with synced status updates across entity boundaries (over signed brokering, keeping forced RLS intact, with `/admin/federation`, case brokering UI, and background SSRF-safe HTTP push worker; live multi-instance peer delivery untested).
- [x] Built-in opt-in Microsoft Graph API mail polling & reply worker (`src/mail_worker.rs`, reusing `domain/src/email.rs`, threading, bilingual thank-you detection, erasure protection, and `FOR UPDATE SKIP LOCKED` outbound replies; tested against a mock Graph HTTP server — live Microsoft 365 mailbox and IMAP/SMTP adapter remain unverified/unbuilt).
- [x] Native SCIM 2.0 directory metadata mapping (`department`, `location`, `manager`, `preferredLanguage`, `languages`; live Entra ID/LDAP sync still unverified).
- [x] Sovereign 15-minute Podman Compose quickstart ([deploy/podman/compose.sovereign.yaml](deploy/podman/compose.sovereign.yaml) and [deploy/podman/README.md](deploy/podman/README.md)) for sovereign on-prem VMs (never exposing bearer tokens to the browser; not yet tested against a live reverse proxy or Entra ID).
