# Tasks

Remaining after release 0.1.0 (2026-12-28). Feature work is in [spec §13](spec/13-tasks.md).

## Handoff — 2026-12-29

All ten items in [§13](spec/13-tasks.md) and the in-repo small gaps are checked off with
limitations. The latest changes add asset register editing, retirement and case impact listing
(`PUT /api/assets/{id}`, `GET /api/assets?all=true`, `GET /api/assets/{id}/cases`), webhook
editing (`PUT /api/webhooks/{id}`), active user directory listing for assignee suggestions
(`GET /api/users`), deletion of unused catalogue items (`DELETE /api/catalogue/{key}`), the
case access inspector (`GET /api/cases/{id}/access`), requester satisfaction surveys with
small-group suppression (`POST /api/cases/{id}/satisfaction`), knowledge article editing and
publishing (`PUT /api/knowledge/{id}`, `GET /api/knowledge?all=true`), and bump the Rust
workspace MSRV to `1.99` (`n-2`). Apply `20261229000003_protect_associations.sql`,
`20261229000004_asset_retirement.sql` and `20261229000005_case_satisfaction.sql` with the
service's `db migrate` before rollout. See [§6.1](spec/06-functional-requirements.md),
[§6.3](spec/06-functional-requirements.md), [§6.7](spec/06-functional-requirements.md),
[§6.8](spec/06-functional-requirements.md), [§6.11](spec/06-functional-requirements.md),
[§6.12](spec/06-functional-requirements.md), [§6.13](spec/06-functional-requirements.md) and
[§9](spec/09-api-surface.md).

`PW_PORT=14593 make test` passed locally with 69 Rust tests (including the PostgreSQL
restore drill), 139 UI unit tests and 29 Chromium tests. The OpenAPI 3.1 validator passed.
Browser tests used stand-ins. Live UI-to-service edits, live external webhook delivery and a
production upgrade remain unverified. No deployment or push was made.

**Remaining open items** are external or deployment/review work: the independent security
review (especially sign-on), Entra ID / federated SSO / token refresh / key rotation tests,
load/failover/production recovery tests, held-back dependency updates (`axa` 0.32 after
cooldown, Rust `1.101`, TypeScript 7 once `typescript-eslint` supports it, `axum-test` 22
once stable), and extracting shared code into `axa` and Lily.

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

## Ideas from HaloITSM ([assessment](spec/lessons/halo/index.md))

- [x] Halo-inspired case workspace with Lily components (breadcrumb, pill toolbar, chevron
  stage stepper, section bar, avatar activity cards — keeping ESM's top nav bar with no sidebar).
- [ ] Quick kind/work queue filters on `/cases` (`My Work`, `Incidents`, `Requests`, `Problems`,
  `Changes`) without adding a sidebar.
- [ ] Department starter packs (HR, IT, Facilities, Finance, Legal) to counter initial admin
  setup complexity.
- [ ] Major incident mode with child-incident linking and broadcast updates.
- [ ] Agent macros / canned responses and one-click resolve with resolution note.
- [ ] Opt-in, tenant-controlled AI insights (triage, summary, draft KB article; gated on OQ-3).
