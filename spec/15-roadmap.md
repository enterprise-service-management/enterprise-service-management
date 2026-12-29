## 15. Roadmap and sources of ideas

Ideas only; no code, schemas or wording were taken. Several of these projects are GPL or AGPL, so implement from
this specification, never from their source.

**Commercial comparison** ([Pink Elephant](https://pinkelephant.co.uk/technology/itsm-platform-comparison/), a
reseller and consultancy, so vendor-influenced): ITIL practices, ESM readiness, contact centre (live chat, virtual
agent, telephony), included AI with the customer's own model tenant for data residency, standard integrations.

**Open source** (their documentation and feature pages):

| Idea | Seen in | Here |
| --- | --- | --- |
| Conditional form questions | GLPI | Built |
| Approval bound to what was approved | FreeITSM | Built (content is fixed) |
| Starter packs per department | Request Tracker | Onboarding demo data only |
| View-only referral to another department | osTicket | Partly: task-only view |
| "Why can this person see this?" inspector | Request Tracker | Built (case visibility rules and active approval cover; no directory group lookup) |
| Starter, mover and leaver packs with access removal | FreeITSM | Planned |
| Delegation and substitute chains | Zammad | Direct approval cover built. No chains |
| Triggers, schedules and agent macros | Zammad | Planned |
| Collision warnings, merge and split | FreeScout, osTicket | Planned |
| Contract, licence and right-to-work expiry register | GLPI, iTop | Planned |
| Recurring work | GLPI | Planned |
| Room and equipment booking | GLPI | Planned |
| Major incident mode and status page | FreeITSM | Planned |
| Impact analysis over assets and services | iTop | Partly: visible cases per asset built; no CMDB service graph |
| Satisfaction surveys with small-group suppression | GLPI | Built (1–5 requester rating on resolved/closed cases; suppressed below 5 responses) |
| Test-to-production configuration promotion | GLPI | Planned |
| Live chat, virtual agent, telephony | commercial comparison | Planned |
| Customer's own AI tenant for data residency | commercial comparison | Planned, with the language model (OQ-3) |
| Statutory multilingual content parity, Active Offer routing & parity analytics | public-sector statutory requirements | Planned (OQ-7) |
| Federated cross-entity ticket & change brokering (preserving forced tenant RLS) | multi-entity public-sector & enterprise | Planned (OQ-6) |
| Operational safety & hazard risk scoring in Change and Major Incident workflows | healthcare, utilities & critical infrastructure | Planned |
| Site/building hierarchy, maintenance windows & access clearances on assets | facilities & field operations | Planned |
| Shared-services & statutory templates (HR SML, Facilities & Estates, FOI/complaints) | public-sector shared services | Planned |
| Sovereign deployment kits & procurement packs (DPIA, ISO 27001, Cyber Essentials Plus) | public-sector procurement | Planned |
| Keyboard-first agent console (`Cmd+K` palette, inline triage) & SSE live queue / collision presence | SvelteKit + Lily + Postgres SSE | Planned |
| PostgreSQL `tsvector` bilingual search & optional `pgvector` local duplicate detection | PostgreSQL native search | Planned |
| Built-in Microsoft Graph / IMAP+SMTP mail worker & Entra ID / LDAP department/manager sync | zero-friction shared-services onboarding | Planned |
