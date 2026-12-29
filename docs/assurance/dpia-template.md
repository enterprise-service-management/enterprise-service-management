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
  - Case content: request subject, description, structured form fields, comments, attachments
    (none stored in v0.1), and satisfaction rating (1–5, aggregate-only).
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
| **Subject-wide DSAR export** | Automated full-subject DSAR bundle export is not yet built; use department-scoped case queries + audit queries until automated. |
| **Encrypted webhook secrets** | Outbound webhook signing secrets are currently stored in PostgreSQL protected by DB access controls and RLS; apply disk/tablespace encryption at rest. |

## 4. Sign-Off

- **Information Asset Owner**: `[Name, Date]`
- **Data Protection Officer**: `[Name, Date]`
- **Senior Information Risk Owner (SIRO)**: `[Name, Date]`
