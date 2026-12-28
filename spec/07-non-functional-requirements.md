## 7. Non-functional requirements

- **7.1 Multi-tenancy.** PostgreSQL row-level security, forced, on every tenant table; every request's statements run
  as the role `esm_app` with the tenant set for the transaction.
- **7.2 Access control.** A PASETO v4.public token with audience `enterprise-service-management` and attributes
  `tenant` (exactly one), `dept` (the departments the caller works in), `access` (`write`, `admin`) and
  `svc`. Every route needs a token except health and the Slack command (which verifies Slack's signature). There is
  no switch to turn authentication off.

  | Caller | Sees of a case |
  | --- | --- |
  | Agent of the owning department | Everything; may work it |
  | Requester | Everything but internal comments; may comment, cancel, reopen, close |
  | Administrator, department not restricted | Everything, read only |
  | Agent of a task's department | If restricted: heading and own tasks. Otherwise everything, read only |
  | Anyone else | `404`: the case does not exist |

- **7.3 Provisioning.** A user deactivated through SCIM is refused although their token is still valid.
- **7.4 Availability.** The service keeps no state outside PostgreSQL, so replicas may be added. Jobs are safe to run
  on every replica. Delivery of events is at least once.
- **7.5 Security.** Webhook delivery refuses private, loopback and metadata addresses. Request bodies are at most 2 MB.
- **7.6 Accessibility.** The UI targets WCAG 2.2 AA; see its spec for what is checked.
