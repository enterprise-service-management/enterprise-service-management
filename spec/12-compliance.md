## 12. Compliance

Aimed at UK GDPR and the Data Protection Act 2018 for internal employee data. Nothing here is certified or assessed.

In place: tenant isolation, restricted departments, logged reads of restricted cases, a tamper-evident audit log
with tail-anchor checkpoint export (`GET /api/audit/anchor`), no storage of assistant questions, ids-only webhooks,
opt-in AES-256-GCM encryption for webhook and federation signing secrets (`ESM_SECRET_KEY` or `ESM_SECRET_KEY_FILE`
with tenant-bound AAD), opt-in case retention (§6.15), audited subject-access export (`GET /api/compliance/dsar/{subject}`,
omitting unseen restricted cases with an explicit count), statutory dual-language parity reporting (`k >= 5` suppression),
FOI 20-working-day starter pack, and in-repo procurement assurance packs (`docs/assurance/`).

Erasure removes the live case, tasks and notes, comments, mail records, status history, escalations,
links, asset associations, satisfaction rating, inbox entries and read receipts. Analytics then exclude that case.
The audit log (including actor ids), webhook events carrying ids, Message-ID fingerprints,
independent records such as users and assets, external copies and backups remain. This is case
erasure only. It does not erase a person's entire history or manage backup retention.

Known limits: the chain shows edits and gaps but not removal of its newest entries unless the
anchor hash is stored outside the database; a database superuser can bypass every control;
arbitrary case field-level encryption and automated key-rotation re-encryption are not built;
and webhook/federation secrets remain plaintext when `ESM_SECRET_KEY` / `ESM_SECRET_KEY_FILE`
is unset. Nothing in this repository is independently certified or audited.
