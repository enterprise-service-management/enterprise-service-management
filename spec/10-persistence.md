## 10. Persistence

PostgreSQL 19; migrations in the service's `migrations/`, run by sqlx. Never edit a released one.

The tenant-scoped rate counters and retry records have forced row security. PostgreSQL counts
admitted requests atomically in transient windows. These operational counts expire without
generating audit entries for ordinary reads. The counter table is unlogged, so a database crash
or failover may reset allowances. Retry records are durable and contain a fingerprint of the subject
and key, a fingerprint of the operation and input, a case id and an expiry. They commit with the
audited change and remain until expiry even after case erasure. No keys, request bodies or
response bodies are cached. The background worker removes expired rows.

Case erasure uses the same database checks and cleanup for explicit and scheduled removal. Both
lock the case and serialize with policy and hold changes within a tenant. The sweep skips locked
cases and takes at most 50 per tenant per run. A tenant-secured table retains only fingerprints
of erased Message-IDs to prevent retries from recreating erased conversations.
Changes to case links and asset attachments serialize with erasure and holds. Deletion triggers
preserve links at both ends of a hold and the held case's asset attachments.

Tasks snapshot the optional approver. The tenant-secured `approval_cover` table has one row per
department and delegator. Expiry is evaluated at statement time, without a scheduled job.

PostgreSQL triggers record one notification in the same transaction as the audited event. A receipt in
`notification_reads` records one person's acknowledgement. Both tables have forced tenant row security.
The inbox uses current department membership, including when counting unread entries.

Threaded email stores Message-IDs, the gateway subject, the sender mailbox and provisioned user id in
`case_mail`. The same table tracks delivery of selected comments. The message text lives in the case or
comment only. Raw MIME and attachments are discarded. It also counts the sends Graph refused and records
when a reply was given up; a reply given up does not block erasure.

Database triggers, not only code, make the audit log append-only, published workflow versions immutable and a
request's content fixed. The migration creates the role `esm_app` and grants it to the migrating user; a service that
connects as a different user needs `GRANT esm_app TO <user>`. The `tenants` table is not row-secured: it holds only
ids and case counters.

Full-text search over catalogue items, knowledge articles and visible cases reads every row of the tenant;
no full-text index serves it. Under forced row-level security PostgreSQL does not pass `@@` to an index,
because the function behind it is not leakproof, so the application role could never use one. Row-level
security is not relaxed for speed. Search has not been measured at volume.

Possible persistence upgrades (keeping forced tenant RLS intact): optional `pgvector` embeddings for
duplicate detection, and optional `sqlx` offline compile-time query verification.
