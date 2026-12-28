## 14. Implementation status

Version 0.1.0, unreleased. "Partly" says what is missing.

| Brief | State |
| --- | --- |
| Unified service catalogue | Built |
| AI-powered self-service and deflection | Partly: lexical suggestions and a Slack slash command. No language model, no agentic actions, no Microsoft Teams |
| Omnichannel case management | Partly: portal, Slack suggestions, and an email intake that expects already-parsed mail. No live chat or telephony; no notifications |
| Intelligent document processing | Partly: patterns over pasted text. No OCR, no file upload, no learning |
| Low-code workflow builder | Built for steps, approvals, conditions, forms and routing rules. No drag-and-drop canvas, no custom actions |
| Cross-departmental orchestration | Built |
| Automated SLA management | Partly: warnings and breaches recorded and published. No notifications, holidays or pause while waiting |
| Pre-built enterprise integrations | Not built: signed webhooks and the API only. No SAP, ServiceNow, CRM or HCM connector |
| SSO, provisioning, RBAC | Partly: token attributes and SCIM users. No OIDC or SAML sign-in; no SCIM groups |
| Audit trails and compliance | Built, within §12's limits |
| High availability and multi-tenancy | Partly: multi-tenant and stateless. No deployment manifests, backups, failover or disaster recovery |
| Real-time analytics and process mining | Partly: figures computed on request and a status-transition map. No live dashboard |
| Request, incident, problem, change and assets | Partly: kinds, links and attached assets. No change calendar, CAB, or CMDB relationships |

In the web UI, not built: changing a case's assignee or priority, adding links or assets to a case, screens for
assets and webhooks, listing inactive catalogue items (the API returns active ones only). Linked cases show as ids.
The UI's browser tests use a stub API; one manual run against the real service (sign-in, request, approval, the main
pages) was made on 2026-12-28. Only Chromium at desktop width was tried.

Mobile apps, translations and a documentation site: not built.
