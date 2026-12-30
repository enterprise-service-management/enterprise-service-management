# Lessons from SuperOps

Assessment of SuperOps (unified PSA, RMM, and Monica AI platform for MSPs and IT teams)
from its feature overview (inspected 2026-12-30). Ideas only — no proprietary wording,
schemas, or source were taken.

## Positioning difference

SuperOps targets **Managed Service Providers (MSPs)** who need billing/invoicing, endpoint
RMM agents, patch management, MDM, and remote control bundled alongside a ticket desk.
Enterprise Service Management (ESM) targets **internal shared-services teams and regulated
public-sector / enterprise institutions** across IT, HR, Facilities, Finance, and Legal
([§1](../../01-purpose-and-vision.md), [§2](../../02-scope.md)).

The right response is to **adopt SuperOps's sharpest service-desk, automation, and MCP
ergonomics** while **firmly keeping RMM/MDM, endpoint scripting, and PSA billing out of scope**
(integrating with Microsoft Intune, Jamf, Fleet, ERP, and PPM instead of rebuilding them).

## What SuperOps does well (and fits ESM)

1. **Fallback default SLAs.** SuperOps prevents tickets from slipping through unconfigured
   gaps by applying a fallback default SLA whenever no specific rule matches. ESM currently
   leaves `response_due` and `resolve_due` null if a `(department, priority)` policy is missing.
2. **Kanban board view alongside list view.** Visual status columns (`New`, `In progress`,
   `Waiting`, `Resolved`) make queue bottlenecks obvious during stand-ups and triage without
   requiring a sidebar.
3. **Reusable Unified Runbooks with approval controls.** Turning operational SOPs into
   executable checklists with optional approval gates bridges static knowledge articles and
   audited ticket execution.
4. **Low-CSAT escalation triggers.** Pairing satisfaction surveys with automated department-lead
   alerts or follow-up workflows turns passive scores into rapid service recovery (while still
   respecting ESM's `k >= 5` analytics suppression and privacy rules).
5. **MCP (Model Context Protocol) interface.** Exposing ESM operations through an opt-in MCP
   server lets enterprise AI assistants query or update cases in natural language—provided
   every MCP call authenticates as the **calling user's bearer token** so forced PostgreSQL
   RLS, `cases::load()`, restricted-department `404`s, rate limits, and audit trails are never
   bypassed.
6. **Similar-ticket & solution suggestions.** Surfacing resolved similar cases right inside
   the agent workspace cuts resolution time—and ESM can ship a sovereign, zero-external-LLM
   version using PostgreSQL `tsvector` over visible cases before any external LLM (OQ-3).
7. **Asset maintenance mode, audit filters & history-preserving retirement.** ESM already
   retires assets while keeping history (`retired = true`); adding an explicit
   `maintenance_mode` flag, asset register filters (site, kind, retired, maintenance), and
   inbound asset sync from Intune/MDM captures the operational benefit without building an RMM.

## What to keep explicitly out of scope (§2)

| SuperOps capability | Why it stays out of ESM | Recommended ESM boundary |
| --- | --- | --- |
| PSA billing, quotes, sales orders, invoicing, tax frameworks, warehouse/PO inventory | Belongs in ERP / Finance systems of record (§2) | Emit signed webhooks / connector actions to ERP/Finance |
| RMM agents, Windows/Mac/Linux patching, PowerShell/VB scripting, MDM (ABM / Android zero-touch), network scans, remote desktop (Splashtop/ISL) | Endpoint agents create a massive privileged attack surface and duplicate dedicated MDM/RMM tools (§2) | Ingest assets and alerts via signed inbound webhooks / Intune & RMM connectors |
| Project & milestone tracking, profitability reports | Separate sibling domain (Project Portfolio Management) | Link cases to external project IDs rather than rebuilding PPM |
| Local passwords & native 2FA | ESM is intentionally passwordless (magic link + OIDC/Entra ID/Keycloak) | Enforce MFA and password policy in the enterprise IdP; optionally add CIDR IP allow-listing on admin/SCIM routes |
| System tray desktop agent | Requires native desktop distribution and maintenance | Keep zero-install browser portal + Slack/Teams/email intake |

## Assessment against ESM today

| SuperOps strength | Current ESM state | Advice |
| --- | --- | --- |
| Fallback default SLA | Missing `(department, priority)` leaves targets `null` | Add optional tenant-level default fallback SLA policy per priority so no case slips through |
| Kanban ticket board | Sortable table + quick queue/kind pills on `/cases` | Add an accessible `Table` / `Board` view toggle on `/cases` (keeping top bar, no sidebar) |
| Task/reply templates & canned responses | Built (`/api/macros`, `/admin/macros`, workflow templates, starter packs) | Add reusable agent-facing operational runbooks with approval gates |
| CSAT surveys & automated escalations | One-time 1–5 CSAT rating built (`POST /api/cases/{id}/satisfaction`) | Add opt-in low-CSAT (`<= 2`) webhook/notification trigger without leaking individual scores in analytics |
| Similar-ticket & solution suggestions | PostgreSQL `tsvector` search built (`GET /api/search`) | Add local-first `POST /api/cases/triage` + similar resolved-case suggestions under forced RLS |
| MCP server for AI assistants | OpenAPI 3.1 contract built (`GET /api/openapi.json`) | Build an opt-in MCP server wrapping the HTTP API with caller bearer-token passthrough (never bypassing RLS) |
| Device retirement preserving history | Built (`retired = true` on assets) | Add `maintenance_mode` flag, register filters, and inbound Intune/RMM asset-sync connector |
| IP whitelisting / 2FA | IdP handles MFA; rate limits & BFF guards built | Document reverse-proxy IP allow-listing and consider opt-in CIDR allow-list for `/scim` and `/api/admin` |

## Concrete ideas added to `tasks.md`

1. **Tenant fallback default SLA policy** so cases in departments without an explicit policy never lose SLA coverage.
2. **Accessible Kanban board toggle on `/cases`** (`Table` | `Board` by status column) keeping keyboard navigation and WCAG 2.2 AA compliance.
3. **Reusable agent runbooks** (structured operational checklists attachable to incidents/changes, with optional approval gates and audit trail).
4. **Low-CSAT follow-up escalation hook** (optional notification/webhook event when rating `<= 2`, preserving analytics privacy and `k >= 5` suppression).
5. **Opt-in MCP (Model Context Protocol) server** over ESM's authenticated HTTP API, forwarding the caller's bearer token so forced RLS, restricted-case `404`s, rate limits, and audit logs apply to every AI assistant tool call.
6. **Local-first similar-case & solution suggestions** using PostgreSQL full-text search under forced RLS (zero external LLM required; complements OQ-3).
7. **Asset `maintenance_mode` flag, register filters, and inbound Intune / RMM asset-sync connector** (integrating endpoint tools rather than rebuilding RMM/MDM).
8. **Optional CIDR IP allow-list** for SCIM and machine/admin endpoints.
