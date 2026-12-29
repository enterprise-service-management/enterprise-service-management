## 14. Implementation status

Working tree after version 0.1.0, released 2026-12-28. "Partly" says what is missing.

| Brief | State |
| --- | --- |
| Unified service catalogue | Built |
| AI-powered self-service and deflection | Partly: lexical suggestions and a Slack slash command. No language model, no agentic actions, no Microsoft Teams |
| Omnichannel case management | Partly: portal, Slack suggestions, and gateway email intake with MIME parsing, threads and agent replies. No direct SMTP or attachment handling. In-app notifications. No live chat, telephony or push alerts |
| Intelligent document processing | Partly: patterns over pasted text. No OCR, no file upload, no learning |
| Low-code workflow builder | Built for steps, named approvals with absence cover, conditions, forms and routing rules. No drag-and-drop canvas, no custom actions |
| Cross-departmental orchestration | Built |
| Automated SLA management | Partly: warnings and breaches recorded and published. Case and task targets pause while waiting. Holiday dates set manually. In-app alerts for agents. No holiday feeds |
| Pre-built enterprise integrations | Signed webhooks and an API with a tested [OpenAPI document](09-api-surface.md). No SAP, ServiceNow, CRM or HCM connector |
| SSO, provisioning, RBAC | Partly: magic-link and OpenID Connect sign-on, token attributes and SCIM users. No SAML; no SCIM groups; direct OIDC sessions are held in one UI process |
| Audit trails and compliance | Case retention, holds, erasure and audit verification, within §12's limits |
| High availability and multi-tenancy | Tenant isolation, shared request limits, case retry records, logical backup and a [tested local restore drill](../RECOVERY.md). No HA deployment manifests, automatic failover or production recovery test |
| Real-time analytics and process mining | Partly: figures computed on request and a status-transition map. No live dashboard |
| Request, incident, problem, change and assets | Partly: kinds, links and attached assets. No change calendar, CAB, or CMDB relationships |

In the web UI, not built: choosing an assignee by name (there is no directory; it is a user id), removing a link or
an asset (nor does the API), editing or retiring an asset, editing a webhook, deleting catalogue items.
The UI's browser tests use stand-ins for every backend; sign-on was run by hand against the real authentication
service and Keycloak (§11). One manual run against the real service (sign-in, request, approval, the main
pages) was made on 2026-12-28. A second the same day, with a stand-in only for sign-on, covered assignee and priority,
linking, assets, webhooks and withdrawing a catalogue item. Neither is automated. Only Chromium at desktop width was
tried.

Mobile apps, translations and a documentation site: not built.
