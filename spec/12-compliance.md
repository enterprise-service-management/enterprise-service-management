## 12. Compliance

Aimed at UK GDPR and the Data Protection Act 2018 for internal employee data. Nothing here is certified or assessed.

In place: tenant isolation, restricted departments, logged reads of restricted cases, a tamper-evident audit log,
no storage of assistant questions, ids-only webhooks and opt-in case retention (§6.15).

Erasure removes the live case, tasks and notes, comments, mail records, status history, escalations,
links, asset associations, satisfaction rating, inbox entries and read receipts. Analytics then exclude that case.
The audit log (including actor ids), webhook events carrying ids, Message-ID fingerprints,
independent records such as users and assets, external copies and backups remain. This is case
erasure only. It does not erase a person's entire history or manage backup retention.

Known limits: the chain shows edits and gaps but not removal of its newest entries (anchor the latest hash outside
the database); a database superuser can bypass every control; there is no subject
access export and no field-level encryption; webhook secrets are stored unencrypted.

Planned compliance accelerators (not yet built): statutory dual-language parity reporting
(with small-group suppression), FOI/statutory complaint working-day clocks, pre-completed DPIA
and ISO 27001 / Cyber Essentials Plus control-mapping packs, and sovereign-hosting deployment
manifests.
