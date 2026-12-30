# Lessons from HaloITSM

Assessment of HaloITSM based on the [PCMag review](https://www.pcmag.com/reviews/haloitsm?googsrc=ai-uk)
and its ticket workspace screenshot (`01Xuuj9lal7gCc4wT1DZ9z0-10`, inspected 2026-12-29).
Ideas only — no proprietary wording, schemas, or source were taken.

> Note: Direct HTTP fetch of the PCMag article returned `403`, so this review relies on
> web-search summaries of the PCMag review alongside direct inspection of the screenshot.

## What HaloITSM does well

1. **Clear, scannable case workspace.** The ticket screen puts a compact breadcrumb strip,
   a horizontal pill action bar (`Escalation`, `Email User`, `Add Note`, `Re-Assign`,
   `Resolve Ticket`), a crisp record-code badge (`[IN-0002997]`) with title, a teal
   chevron stage pipeline (`Triage → In Progress → Resolved`) with timestamps, an
   underlined section tab bar (`Progress`, `Related Assets`, `AI Insights`, `Additional Fields`,
   `View Log`), and clean activity cards with avatar + actor + status pill.
2. **All-inclusive capabilities without tier-gating.** Reviewers highlight that HaloITSM
   includes ITIL practices (incidents, major incidents, problems, changes, requests),
   asset/CMDB tracking, project management, SLAs, self-service, and AI triage/summarisation
   in one platform rather than locking essentials behind add-ons.
3. **Strong CMDB & lifecycle visibility.** Hardware and software assets tie directly into
   related cases and multi-site dependency views.
4. **Built-in AI triage and knowledge drafting.** Automated classification, sentiment-based
   escalation, resolution summaries, and suggested knowledge articles reduce agent toil.
5. **High configurability across departments.** Works for IT and non-IT teams (such as HR)
   with structured workflows instead of chaotic email queues.

## Trade-offs and cautions noted by reviewers

- **Initial setup complexity.** Deep configurability creates an overwhelming admin surface
  for new teams. ESM should counter this with opinionated defaults, starter packs per
  department, and progressive disclosure rather than exposing every toggle at once.
- **Price and licensing overhead.** Commercial per-agent pricing (~$95/agent/month) is steep
  for smaller teams. ESM's open, self-hosted, single-binary + PostgreSQL footprint is an
  advantage to preserve.
- **Left icon sidebar vs. ESM's shell rule.** HaloITSM uses a permanent dark-teal vertical
  icon rail on the left. ESM's UI contract keeps a **top navigation bar with the hamburger
  leftmost and no sidebar** so desktop and narrow screens keep maximum horizontal width for
  tables and forms. We adopt HaloITSM's *case workspace hierarchy* (breadcrumb, pill toolbar,
  chevron stage bar, section strip, activity cards) without adding a sidebar.

## Assessment against ESM today

| HaloITSM strength | Current ESM state | Advice |
| --- | --- | --- |
| Case workspace visual hierarchy | Now adopting breadcrumb, pill action bar, chevron stage stepper, section strip, and avatar activity cards using Lily components | Keep strict CSP, Lily theme tokens, high-contrast WCAG 2.2 AA compliance, and one primary button per screen |
| Record-code formatting (`[IN-0002997]`) | Cases have `kind` (`request`, `incident`, `problem`, `change`) and `number` | Display compact kind-prefixed codes (`RQ`, `IN`, `PR`, `CH`) on case headers while keeping numeric URLs/confirmations |
| Multi-case tabs in workspace | Single case view at `/cases/[id]` | Keep URL-based navigation; consider a recent-cases strip later rather than stateful in-app browser tabs |
| Major incident mode & dedicated queues | Case kinds (`incident`, `problem`, `change`, `request`) exist; no major-incident flag or status page | Add major-incident flagging and child-incident linking next |
| CMDB & asset impact | Asset register editing, retirement, and visible cases per asset (`GET /api/assets/{id}/cases`) are built | Add asset-to-asset dependencies only if needed; keep out of scope of a full CMDB (§2) |
| AI triage, summarisation & KB drafting | Lexical self-service only (§8.4, OQ-3) | Keep AI pluggable and opt-in with customer-owned model tenancy and strict privacy boundaries |
| Supplier logging & appointments | Not built | Keep external supplier handoff via signed webhooks; evaluate scheduling only if requested |
| Admin onboarding simplicity | Manual department, workflow, catalogue, and SLA setup | Build one-click department starter packs (HR, IT, Facilities, Legal, Finance) to avoid HaloITSM's steep initial setup curve |

## Concrete ideas added to the backlog

1. **Halo-inspired case workspace in SvelteKit + Lily** (implemented next): breadcrumb nav,
   pill quick-action toolbar, `[KIND-NUMBER]` code badge, teal chevron status pipeline,
   underlined section jump bar, and avatar-headed activity cards.
2. **Department starter packs** to eliminate initial setup complexity (the top con cited in
   the HaloITSM review).
3. **Major incident mode** with linked child incidents and stakeholder updates.
4. **Canned responses / agent macros** and quick "Resolve with note" action.
5. **Pluggable AI insights tab** (triage suggestion, resolution summary, draft KB article)
   gated behind customer-chosen model policy (OQ-3) and never sending restricted case content
   without explicit tenant opt-in.
6. **Saved queue views / kind filters** (`Incidents`, `Requests`, `Problems`, `Changes`,
   `My Work`) on `/cases` so agents can jump directly to their work queue in one click.

## Strategic positioning against HaloITSM

Rather than competing feature-for-feature on general-purpose IT/MSP tooling, ESM's strongest
advantage in regulated public-sector and multi-entity enterprise deployments is solving the
structural friction commercial per-agent tools struggle with:

- **Statutory multilingual parity** (paired-language catalogue/KB/SLA content, Active Offer
  language-skill routing, and small-group-suppressed parity reporting).
- **Federated multi-entity brokering** (explicit, signed cross-entity ticket/change handoffs
  that preserve forced PostgreSQL tenant RLS rather than weakening it).
- **Operational safety & non-IT shared services** (hazard risk scoring on Change/Major
  Incident, site/building/maintenance/clearance metadata on field assets, and ready-to-run
  HR, Facilities & Estates, and FOI/statutory complaint templates).
- **Open-source public-sector economics** (zero per-agent licensing friction under the
  existing multi-licence including `OGL-UK-3.0`, single-command sovereign deployment, and
  pre-completed DPIA / ISO 27001 / Cyber Essentials Plus procurement packs).

## Deeper platform capability review (`usehalo.com/platform`, 2026-12-30)

Direct inspection of `https://www.usehalo.com/platform` and its capability subpages
(`/platform/service-management`, `incident-management`, `major-incident-management`,
`problem-management`, `change-management`, `asset-management-cmdb`, `asset-discovery`,
`knowledge-management`, `self-service-portal`, `omnichannel-ticketing`, `collaboration`,
`customer-sla-management`, `reporting-analytics`, `sequences`, `supplier-management`,
`contract-management`, `stock-management`, `time-tracking`, `project-management`, `finance`,
`customer-help-centre`, `sales-crm`, `marketing`, and `/halo-ai`) shows Halo evolving from a
single ITSM tool into a five-suite monolith (**ITSM + ESM + CSM + CRM/Marketing + PSA**),
recently reinforced by **Halo Discovery** (agent/agentless network scanning) and **Halo AI**
(conversational + event-driven process agents, native MCP servers, Skills, and a tenant
"Blueprint" semantic schema map).

### Stay firmly out of scope (§2)

| Halo platform module | Why ESM should NOT build it |
| --- | --- |
| Sales CRM, Marketing & email drip Sequences (`/platform/sales-crm`, `marketing`, `sequences`) | Commercial revenue/marketing automation; completely outside internal enterprise service delivery. |
| Finance, Billing, Quotes, Sales Orders, Subscription Reselling & Time Tracking (`/platform/finance`, `time-tracking`, `contract-management`) | MSP/PSA commercial billing; ESM is an internal/public-sector service desk, not a billing engine. |
| Stock, Inventory & Purchase Orders (`/platform/stock-management`) | Belongs in ERP/procurement; integrate via ESM's signed outbound connectors (`POST /api/connectors`). |
| Project Management (`/platform/project-management`) | Separate portfolio/project discipline (covered by sibling PPM system, not embedded in ESM). |
| Agent & Agentless Network Discovery (`/platform/asset-discovery`) | Rebuilding endpoint/SNMP scanners duplicates Intune, Jamf, Fleet and Lansweeper; ingest inventory via ESM's idempotent `POST /api/assets/sync` instead. |
| External Customer/Supplier Portal & Social Media Ticketing (`/platform/customer-help-centre`, `supplier-management`) | Public-facing CRM/B2B portals expand auth and tenant threat surfaces; keep external suppliers on signed connectors/webhooks and contract renewals on `POST /api/schedules`. |

### High-value ideas worth adopting into ESM

| Halo capability | Current ESM state | Advice & guardrail |
| --- | --- | --- |
| **Known Error Database (KEDB) & Problem-to-Incident bulk resolution** (`/platform/problem-management`) | `problem` kind, case links (`caused_by`, `resolved_by`) and major-incident `broadcast` exist, but problems have no structured workaround field surfaced on linked incidents or bulk-resolve action. | Add an optional `workaround` / Known Error flag on `problem` cases surfaced automatically on linked incidents, plus opt-in bulk broadcast/resolve for linked own-department incidents (reusing major-incident guardrails). |
| **Change Calendar, Change Types & Freeze/Blackout Windows** (`/platform/change-management`) | `change` kind, hazard scoring (`PUT /api/cases/{id}/hazard`), and N-of-M quorum CAB voting exist, but no scheduled window, conflict warning, or freeze periods. | Add optional `change_type` (`standard`/`normal`/`emergency`) and `planned_start`/`planned_end` on `change` cases, tenant change-freeze windows, asset-overlap conflict detection, and a calendar view. |
| **Auto-initiated Post-Incident Review (PIR)** (`/platform/major-incident-management`) | Major incident flag, child linking, `broadcast`, and reusable `runbooks` exist, but closure does not prompt/initiate a PIR or problem record. | Offer opt-in PIR runbook attachment or linked `problem` case creation when a major incident resolves, keeping the full timeline auditable. |
| **Point-of-resolution Knowledge Capture** (`/platform/knowledge-management`) | KB authoring, unpublished drafts, helpfulness votes and stale-review queues exist, but require manual copy from resolved cases. | Add a one-click "Draft KB article from resolution" action creating an **unpublished draft** in the owning department, stripping internal notes and requiring human review before publishing (critical for restricted departments). |
| **Deterministic "Thank You" Detection on resolved email threads** (`/halo-ai`) | Raw email gateway ignores automatic/machine mail (`domain/src/email.rs`), but a polite "Thanks!" reply can needlessly reopen a resolved case. | Add deterministic, bilingual (e.g. `en`/`cy`/`fr`), zero-LLM acknowledgement detection in `domain/src/email.rs` so brief gratitude replies append as comments without reopening the case or restarting SLA timers. |
| **Internal `@mention` collaboration in case comments** (`/platform/collaboration`) | Internal notes, personal inbox notifications and collision presence exist, but no `@mention` routing. | Resolve `@username` mentions in comments strictly against active directory users who already have read access to the case (`404`/no-op for unpermitted users — never leaking restricted cases) and emit a `case.mentioned` inbox entry. |
| **Portal Service Status / Outage Banner** (`/platform/self-service-portal`) | Major incidents exist internally, but employees visiting `/` cannot see active outage or planned-maintenance notices before opening duplicate tickets. | Add opt-in, explicitly published service-status advisories shown at the top of `/` (never auto-publishing raw internal or restricted case subjects). |
| **Native MCP Server + Caller-Scoped Tenant Blueprint** (`/halo-ai`) | `GET /api/openapi.json` exists; caller-scoped `POST /api/mcp` is next in the backlog. | Pair `POST /api/mcp` with a read-only `get_blueprint` tool returning the caller's permitted departments, active catalogue form schemas, and workflow keys under forced RLS so external AI agents (Claude, Copilot, Codex, Gemini) understand tenant structure without ever seeing restricted data. |
| **Named-owner KB approval & usage analytics** (`/platform/knowledge-management`) | Articles have `review_due_at`, `helpful_yes`/`helpful_no`, and `published` toggle, but no named owner or deflection-by-article breakdown. | Lightweight future addition: optional `owner` subject on articles and per-article helpfulness/deflection counts in `/insight`. |
