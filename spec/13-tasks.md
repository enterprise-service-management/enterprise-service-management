## 13. Tasks

Open work, in suggested order. Tick with what was not built.

- [x] T-1 Sign-on as in Portfolio: magic link, federated SSO link, direct OpenID Connect (§7.2a). Not built: the
  Redis session store (run one UI replica, or sticky sessions), demonstration mode, SAML. Not tested: Entra ID, the
  federated link against a configured authentication service.
- [ ] T-2 Email intake that parses mail itself, with threading, loop protection and replies.
- [ ] T-3 Notifications to requesters and agents.
- [ ] T-4 Delegation and absence cover for approvers.
- [ ] T-5 Retention, erasure and legal hold, keeping the audit chain verifiable.
- [ ] T-6 Public holidays. Pausing targets while waiting is built (§6.6); task due times do not pause.
- [ ] T-7 Paging of lists. The case list is paged; the audit log, knowledge, assets and tasks are still capped.
- [ ] T-8 Published OpenAPI document checked in tests.
- [ ] T-9 Rate limits and idempotency keys.
- [ ] T-10 Backup, restore drill and a high-availability deployment guide.
