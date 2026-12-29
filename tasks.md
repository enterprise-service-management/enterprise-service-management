# Tasks

Remaining after release 0.1.0 (2026-12-28). Feature work is in [spec §13](spec/13-tasks.md).

## Review

- [x] Reviewed the unattended changes from 2026-12-28 (`4ed6e75..v0.1.0`). Fixed unchanged case updates,
  drafts and filters across navigation, and precision of paused SLA deadlines. This was a code review with
  automated tests. The independent sign-on review remains open.
- [ ] Independent security review, above all of sign-on.

## Held-back updates

- [ ] `axa` 0.32 and `axa-test` 0.23: inside the release cooldown on 2026-12-28; they need `rust-version` 1.99.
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

- [ ] Links and attached assets cannot be removed; assets and webhooks cannot be edited.
- [x] Knowledge, assets and ready tasks now have pages. The audit log already accepts `after`.
- [x] Task due times pause while a case waits.
- [ ] Extraction into axa and Lily: [candidates](spec/extraction-candidates.md).
