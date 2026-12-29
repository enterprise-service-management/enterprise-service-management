## 13. Tasks

Open work, in suggested order. Tick with what was not built.

- [x] T-1 Sign-on as in Portfolio: magic link, federated SSO link, direct OpenID Connect (§7.2a). Not built: the
  Redis session store (run one UI replica, or sticky sessions), demonstration mode, SAML. Not tested: Entra ID, the
  federated link against a configured authentication service.
- [x] T-2 Gateway email intake with MIME parsing, threading, loop protection and replies (§6.3a). No
  direct SMTP, attachments or quoted-history removal. Not tested with a live mail gateway.
- [x] T-3 In-app notifications for requesters and agents (§6.14). No push, automatic email alerts or
  backfill of earlier events.
- [x] T-4 Named approvals with time-limited absence cover (§6.5). No substitute chains or directory picker.
- [x] T-5 Department case retention, explicit erasure and legal holds (§6.15). Audit retained.
  No subject-wide erasure or deletion of backups and external copies.
- [x] T-6 Public holidays by date. No automatic imports. Case and task targets pause while waiting (§6.6).
- [x] T-7 Paging of cases, audit log, knowledge, assets and ready tasks. No snapshot across pages.
- [x] T-8 Published OpenAPI 3.1 document checked against the service routes (§9). No generated
  clients or exhaustive runtime validation of payloads.
- [x] T-9 Shared read and write rate limits and idempotency keys for case intake, updates, comments
  and decisions (§9). No anonymous traffic limits or general replay of administrative writes.
- [x] T-10 Logical backup, two-tenant restore drill and [high-availability guide](../RECOVERY.md).
  No managed backups, automatic failover or production recovery test.
