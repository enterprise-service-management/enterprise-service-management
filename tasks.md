# Tasks

Remaining after release 0.1.0 (2026-12-28). Feature work is in [spec §13](spec/13-tasks.md).

## Handoff — 2026-12-29

All ten items in [§13](spec/13-tasks.md) are checked off with limitations. The latest change
adds removal of outgoing links and asset attachments from the case page and API. Apply
`20261229000003_protect_associations.sql` with the service's `db migrate` before rollout.
The shared policy restricts DELETE. The handlers also require administrator access and
membership in the owning department. A legal hold on either end protects a link. See
[§6.7](spec/06-functional-requirements.md) and [§9](spec/09-api-surface.md#case-links-and-assets).

`PW_PORT=14593 make test` passed locally with 60 Rust tests (including the PostgreSQL
restore drill), 139 UI unit tests and 29 Chromium tests. The OpenAPI 3.1 validator passed.
Browser tests used stand-ins. A live UI-to-service removal and a production upgrade remain
unverified. No deployment or push was made.

**Suggested next item** is editing an asset in the register. Start with §6.7 and §9,
the service's `src/routes/admin.rs` and the UI's `src/routes/admin/assets/`. Decide whether
tags can change. Preserve asset ids and existing case attachments, and test tenant isolation,
duplicate tags, permissions and audit records. Keep webhook editing separate. The independent
sign-on review and deployment checks below are still open.

## Review

- [x] Reviewed the unattended changes from 2026-12-28 (`4ed6e75..v0.1.0`). Fixed unchanged case updates,
  drafts and filters across navigation, and precision of paused SLA deadlines. This was a code review with
  automated tests. The independent sign-on review remains open.
- [ ] Independent security review, above all of sign-on.

## Held-back updates

- [ ] `axa` 0.32 and `axa-test` 0.23: inside the release cooldown on 2026-12-28 (workspace `rust-version` is now 1.99).
- [ ] Rust 1.101: no `rust:1.101.0-trixie` image yet.
- [ ] TypeScript 7: `typescript-eslint` does not support it.
- [ ] `axum-test` 22: only a release candidate.

## Repository

- [ ] Turn on Dependabot alerts on GitHub (they are disabled).
- [ ] No container images, documentation site, Homebrew or winget packages are published.

## Not verified

- [ ] Sign-on with Microsoft Entra ID, and the SSO link federated by the authentication service.
- [ ] Token refresh and signing-key rotation against a real provider.
- [ ] Browsers other than Chromium, and narrow screens.
- [x] Local PostgreSQL backup and restore drill with synthetic data ([guide](RECOVERY.md)).
- [ ] Load, failover and restore from protected backups in a production-like environment.

## Small gaps

- [x] Administrators in the owning department can remove outgoing links and detach assets.
- [x] Edit assets in the register.
- [x] Edit webhook settings.
- [x] Knowledge, assets and ready tasks now have pages. The audit log already accepts `after`.
- [x] Task due times pause while a case waits.
- [ ] Extraction into axa and Lily: [candidates](spec/extraction-candidates.md).
