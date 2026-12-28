## 12. Compliance

Aimed at UK GDPR and the Data Protection Act 2018 for internal employee data. Nothing here is certified or assessed.

In place: tenant isolation, restricted departments, logged reads of restricted cases, a tamper-evident audit log,
no storage of assistant questions, ids-only webhooks.

Known limits: the chain shows edits and gaps but not removal of its newest entries (anchor the latest hash outside
the database); a database superuser can bypass every control; there is no retention or erasure schedule, no subject
access export and no field-level encryption; webhook secrets are stored unencrypted.
