## 12. Compliance

Aimed at UK GDPR and the Data Protection Act 2018 for internal employee data. Nothing here is certified or assessed.

In place: tenant isolation (forced PostgreSQL RLS), restricted departments, logged reads of restricted cases, a
tamper-evident hash-chained audit log with tail-anchor checkpoint export (`GET /api/audit/anchor`), redaction of restricted
departments' case activity from administrators who are not their members (§6.10), no storage of
assistant questions or uploaded document-extraction bytes, ids-only webhooks, opt-in AES-256-GCM at-rest encryption
with zero-downtime key rotation (`ESM_SECRET_KEY` / `ESM_SECRET_KEY_FILE`, `ESM_SECRET_KEY_PREVIOUS`,
`POST /api/compliance/rotate-secrets`) for webhook, federation peer, connector, and tenant AI API secrets, optional
CIDR IP allow-list (`ESM_ADMIN_IP_ALLOWLIST`, judging the peer or a `TRUSTED_PROXIES` client address) for
`/scim/*`, sensitive machine routes and every administrator operation, opt-in case retention
(§6.15), audited subject-access export (`GET /api/compliance/dsar/{subject}`, omitting unseen restricted cases and
including attachment metadata only; it names, in `restricted_departments_omitted`, every restricted department the
caller is not a member of, so that each can run its own export, and never says how many cases a person has there
or whether they have any, also in its count of their audit events), statutory dual-language parity reporting (`k >= 5` suppression),
default-off tenant AI policy strictly excluding restricted cases unless opted in and never transmitting internal notes,
FOI 20-working-day starter pack, and in-repo procurement assurance packs (`docs/assurance/`). An uploaded file is
recorded `clean` only when the scanner named by `ESM_CLAMAV_ADDR` passed it; with none configured it is `unscanned`
and can still be downloaded.

Erasure removes the live case, tasks and notes, comments, attachments (via `ON DELETE CASCADE`), unpublished
knowledge drafts made from the case, mail records, status
history, escalations, links, asset associations, satisfaction rating, AI action proposals, inbox entries and read
receipts. Analytics then exclude that case. The audit log (including actor ids), webhook events carrying ids,
Message-ID fingerprints, independent records such as users and assets, external copies and backups remain. This is case
erasure only. It does not erase a person's entire history or manage backup retention.

Known limits: the chain shows edits and gaps but not removal of its newest entries unless the anchor hash is stored
outside the database; a database superuser can bypass every control; arbitrary case field-level encryption is not
built; and outside production, signing/API secrets are stored as plaintext when `ESM_SECRET_KEY` / `ESM_SECRET_KEY_FILE` is
unset. A production-like service without the key refuses to store a new or changed secret (`422`); secrets already
stored as plaintext stay until rotated. Nothing in
this repository is independently certified or audited.
