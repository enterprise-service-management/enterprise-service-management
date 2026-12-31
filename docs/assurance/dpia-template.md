# Data Protection Impact Assessment (DPIA) — Template

> Draft template for deploying **Enterprise Service Management (ESM)** in UK/EU public-sector and
> regulated enterprise environments. Complete the bracketed deployment-specific sections with your
> Data Protection Officer (DPO) before go-live.

## 1. Processing Overview

- **System**: Enterprise Service Management (Rust/Axum API + SvelteKit BFF + PostgreSQL 19).
- **Controller**: `[Organisation Name]`
- **Purpose**: Intake, routing, approval, and resolution of employee and citizen service requests
  across IT, HR, Facilities, Finance, and Legal departments.
- **Data subjects**: Employees, contractors, and (where FOI/statutory complaints are enabled)
  external applicants.
- **Categories of personal data**:
  - Account identity: subject identifier, display name, department memberships, active status.
  - Case content: request subject, description, structured form fields, comments, attachments (the files
    themselves are stored in PostgreSQL; they are scanned for malware only when `ESM_CLAMAV_ADDR` is set), and
    satisfaction rating (1–5, aggregate-only).
  - Audit trail: actor subject ID, action name, target UUID, and non-content state metadata.

## 2. Built-in Privacy & Technical Controls

| Control | Implementation in ESM |
| --- | --- |
| **Hard tenant isolation** | Every tenant query runs inside `db::begin` with PostgreSQL `ENABLE` + `FORCE ROW LEVEL SECURITY` scoped to `esm.tenant`. |
| **Confidential departments** | Restricted departments (e.g. HR, Legal) hide case subjects and content from outside administrators. Cross-department task assignees see only their task and the catalogue item name. Unseen cases return `404`. |
| **Audit log minimisation** | Hash-chained `audit_log` records actor IDs, entity IDs, and state transitions only — never case subjects, comments, macro text, or hazard summaries. |
| **Access transparency** | `GET /api/cases/{id}/access` shows who can see a case; inspecting or viewing restricted cases is itself audited as `case.read`. |
| **Small-group suppression** | Satisfaction averages (`/api/analytics/summary`, `/api/analytics/export`) and language-parity medians (`/api/analytics/language-parity`) suppress groups with fewer than 5 records (`k >= 5`). |
| **Retention & erasure** | Opt-in per-department automatic erasure (`PUT /api/retention`), legal holds (`PUT /api/cases/{id}/legal-hold`), and confirmed permanent erasure (`POST /api/cases/{id}/erase`) for terminal cases. |
| **Browser token isolation** | SvelteKit BFF holds only `__Host-mxi_*` `httpOnly`, `Secure`, `SameSite=Lax` cookies; bearer tokens never reach browser JavaScript. |
| **Zero external AI calls by default** | Self-service assistant and document extraction run locally with no external LLM or third-party telemetry. |

## 3. Residual Risks & Operational Responsibilities

| Risk | Mitigation / Action Required Before Go-Live |
| --- | --- |
| **Independent security review** | Not yet completed. Schedule an independent assessment of sign-on, BFF proxy, and RLS policies prior to production exposure. |
| **Backup retention vs. erasure** | Erased cases remain in historical database backups until backup rotation expires. Document backup retention window in `[Backup Policy]`. |
| **Subject access requests** | `GET /api/compliance/dsar/{subject}` exports the subject's profile, the cases they requested (with public comments and attachment details) and a count of audit entries. It does not include attachment files, internal notes, cases where the person appears only as an agent, approver, commenter or in free text, or restricted departments the exporting administrator does not work in (counted). Check those by hand before answering. |
| **Signing secrets and AI provider keys** | Sealed with AES-256-GCM under `ESM_SECRET_KEY`. Production refuses to store one without the key; outside production they are stored as plain text. Set it, hold it outside the database, back it up (see [RECOVERY.md](../../RECOVERY.md)) and apply encryption at rest to the database. |
| **Third-party AI provider** | Off unless an administrator enables a tenant AI policy. Then a case's subject, description and latest public comments go to the configured provider when staff ask for help with it: cover it in the processor agreement, or leave the policy off. |

## 4. Sign-Off

- **Information Asset Owner**: `[Name, Date]`
- **Data Protection Officer**: `[Name, Date]`
- **Senior Information Risk Owner (SIRO)**: `[Name, Date]`
