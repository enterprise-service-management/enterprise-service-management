# ISO/IEC 27001:2022 & Cyber Essentials Plus Control Mapping

Honest mapping of ESM's implemented technical controls against ISO/IEC 27001:2022 Annex A and
UK Cyber Essentials Plus requirements, explicitly distinguishing what is built and tested from
what remains an operator or pre-production responsibility.

## Control Mapping

| Control Area | ISO 27001:2022 | Cyber Essentials | ESM Status & Evidence |
| --- | --- | --- | --- |
| **Access control & least privilege** | A.5.15, A.8.2, A.8.3 | User Access Control | **Implemented & tested**: Bearer token verification (PASETO and/or OIDC PKCE + fail-closed JWKS), per-department RBAC, restricted departments, `404` on unseen cases, `DELETE` restricted to administrators. |
| **Multi-tenant data segregation** | A.8.3, A.8.22 | Boundary Firewalls / Isolation | **Implemented & tested**: PostgreSQL `FORCE ROW LEVEL SECURITY` on every tenant table (`db::begin`), verified by cross-tenant isolation tests in `tests/main.rs`. |
| **Audit logging & tamper evidence** | A.8.15 | Security Monitoring | **Implemented & tested**: SHA-256 hash-chained `audit_log` written in the same DB transaction as every mutation; `GET /api/audit/verify` checks chain integrity. External off-host hash anchoring is not yet built. |
| **Secure software development** | A.8.25, A.8.28 | Security Update Management | **Implemented & tested**: Spec-first workflow, `#![forbid(unsafe_code)]` in domain crate, `clippy -D warnings`, OpenAPI 3.1 contract tests, strict CSP, WCAG 2.2 AA axe checks. |
| **Rate limiting & DoS resilience** | A.8.6 | Boundary Protection | **Implemented & tested**: Per-tenant, per-subject PostgreSQL-backed read/write rate windows returning `429` + `Retry-After`. |
| **Idempotency & replay safety** | A.8.24 | — | **Implemented & tested**: 24-hour `Idempotency-Key` replay protection with re-checked caller permissions. |
| **Backup & recovery** | A.8.13 | Backup & Recovery | **Partially verified**: Local PostgreSQL backup/restore drill (`RECOVERY.md`, `recovery_drill` test) passes on synthetic data; production-like failover and encrypted off-site restore remain unverified. |
| **Vulnerability & patch management** | A.8.8 | Patch Management | **Operator action**: Enable GitHub Dependabot alerts, run `cargo audit` / `pnpm audit` in CI, and patch base container images on a 14-day SLA. |
| **Independent penetration test** | A.8.29 | CE+ External/Internal Audit | **Open**: Independent security review (especially sign-on and real Entra ID / OIDC key rotation) is required before production sign-off. |
