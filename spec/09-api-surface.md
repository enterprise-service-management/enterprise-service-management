## 9. API surface

JSON over HTTP; errors are RFC 9457 problems. `/_health/live`, `/_health/ready` and `/_health/startup` are open.

The [OpenAPI 3.1 document](../enterprise-service-management-service-with-rust/openapi.json) describes
the service, including health probes, SCIM, signed Slack commands and mail gateway operations.
`GET /api/openapi.json` returns the same JSON file to an authenticated caller. It contains no
tenant-specific data. Use the service origin as the base URL.

Cases and ready tasks take `limit` (1–200, default 200) and `offset` (default 0). Assets, active
users and published articles use the same parameters with a default and maximum of 500. Offsets
count only visible rows.
For the audit log, pass the last sequence number as `after` for up to 200 further entries.

A working SLA calendar can include `holidays`, an array of local dates in YYYY-MM-DD format. Missing
or empty means no exclusions. Saving a policy replaces its calendar.

| Method and path | Who |
| --- | --- |
| GET /api/openapi.json | any authenticated caller |
| GET /api/me | any, includes `unread_notifications` |
| GET, POST /api/status-notices; DELETE /api/status-notices/{id} | any (`GET` active published portal advisories); staff or admin (`POST`); admin (`DELETE`); explicitly authored advisories only |
| GET, PUT /api/languages | any; admin (tenant primary and optional secondary official language codes) |
| GET /api/notifications | caller's inbox, newest first, `limit` 1–200 (default 50) and `offset` (default 0) |
| POST /api/notifications/{id}/read | recipient with write access, 404 if unseen |
| GET, POST /api/departments | any; admin |
| PUT /api/retention | admin in the department |
| PUT /api/cases/{id}/legal-hold | admin in the owning department |
| POST /api/cases/{id}/erase | admin in the owning department |
| GET, POST /api/workflows | any; admin |
| GET /api/starter-packs; POST /api/starter-packs/{key}/apply | admin; idempotent installer for built-in department starter packs (`it`, `hr`, `facilities`, `finance`, `legal`). Creates the tenant if it is new. Every pack item has a service target at its priority |
| GET, POST /api/schedules; DELETE /api/schedules/{id}; POST /api/schedules/run | admin (recurring service requests and one-off expiry triggers; also run automatically by the background worker using `FOR UPDATE SKIP LOCKED`) |
| GET, POST /api/catalogue; DELETE /api/catalogue/{key} | any; admin (`GET ?all=true`, with inactive items: admin; `DELETE` requires department membership when restricted and refuses items with cases with 422) |
| GET, PUT /api/sla-policies; GET, PUT /api/sla-policies/defaults | any; admin (department+priority policies plus tenant-level fallback defaults per priority) |
| GET, PUT /api/ola-policies | any; admin (internal task handoff targets per task department and priority) |
| GET, POST /api/assets; PUT /api/assets/{id}; POST /api/assets/sync | staff (`GET`, optional `kind`, `site`, `maintenance` filters); admin (`GET ?all=true`, `POST`, `PUT`); admin or `svc` (`POST /api/assets/sync` idempotent upsert by tag preserving UUIDs and case attachments; a descriptive field left out or `null` is kept, `""` clears it) |
| GET /api/assets/{id}/cases | staff (visible cases attached to this asset, up to 200, `404` if asset unknown) |
| GET, POST /api/assets/{id}/dependencies; DELETE /api/assets/{id}/dependencies/{target} | staff (`GET`); admin (`POST`/`DELETE`, acyclic dependency graph between assets) |
| GET /api/users | staff (active provisioned `user_name` and `display_name`, ordered by display name then user name) |
| GET, POST /api/webhooks; PUT, DELETE /api/webhooks/{id} | admin |
| POST /api/requests | any |
| GET /api/cases (`status`, `queue`, `kind`, `mine`, `assigned`) | visible cases, at most 200; `mine` keeps those the caller requested, `assigned` those assigned to the caller |
| GET, PATCH /api/cases/{id} | §7.2 |
| GET /api/cases/{id}/access | owning department, or admin on unrestricted cases (`404` if unseen) |
| POST /api/cases/{id}/comments, /api/cases/{id}/links, /api/cases/{id}/assets | §7.2 |
| POST /api/cases/{id}/merge | agent of the owning department of both cases; same department, neither finished; closes the source as a duplicate of the target |
| GET, POST /api/cases/{id}/attachments | anyone who sees the case, except through a task only (`GET`); the requester or owning-department staff (`POST`, base64, at most 1,499,000 bytes) |
| GET, POST /api/knowledge/{id}/attachments | readers of the article (`GET`); the owning department's staff or admin (`POST`) |
| GET, DELETE /api/attachments/{id} | whoever may list it (`GET`, downloads the bytes); `DELETE`: the uploader or an owning-department administrator for a case, the owning department's staff or admin for an article |
| GET, PUT /api/ai/policy | admin (tenant provider, model, write-only key, restricted-case switch, allowed tools, daily limit) |
| POST /api/cases/{id}/ai/assist | owning-department agent; needs an enabled policy; sends public comments, never internal notes, to the provider |
| GET, POST /api/cases/{id}/ai/actions | owning-department agent; lists and records proposed actions, within the policy's tools and daily limit |
| POST /api/cases/{id}/ai/actions/{action_id}/decide | owning-department agent; `approve` or `reject`, once |
| GET /api/config/export | admin (configuration only: no cases, comments, users or audit entries; a tenant with nothing configured gets an empty bundle) |
| POST /api/config/import | admin (`schema_version` 1 bundle; `dry_run` previews and changes nothing) |
| GET, PUT /api/settings/semantic | admin (tenant switch for similar-case suggestions) |
| DELETE /api/cases/{id}/links/{to}/{relation} | remove this outgoing link under the access rules in §6.7 |
| DELETE /api/cases/{id}/assets/{asset} | detach one asset by UUID, administrator in the owning department |
| POST /api/cases/{id}/tasks/{key} | the task's department |
| POST /api/cases/{id}/satisfaction | requester on a resolved or closed case, once (`rating` 1–5) |
| POST /api/cases/{id}/broadcast | owning department agent on a major incident or problem record; broadcasts update (and optional child resolution) to linked own-department cases |
| POST /api/cases/{id}/pir | owning department agent on a resolved or closed major incident (`404` if unseen); spawns a linked PIR/problem case (`caused_by`) and/or attaches a PIR checklist runbook |
| PUT /api/cases/{id}/workaround | owning department agent on a `problem` case (`404` if unseen); records Known Error Database (KEDB) flag and approved workaround, surfaced automatically as `linked_known_errors` on visible linked cases |
| PUT /api/cases/{id}/schedule; GET, POST /api/change-freezes; DELETE /api/change-freezes/{id}; GET /api/changes/calendar | owning department agent (`PUT /schedule` sets `change_type` `standard`/`normal`/`emergency` and `planned_start`/`planned_end`, returning overlapping freeze and shared-asset conflicts; an overlapping change the caller could not see in the calendar is not listed, only counted in `hidden_asset_overlaps`); admin manages freeze periods; staff views visible change calendar |
| POST /api/cases/{id}/draft-article | owning department agent on a resolved or closed case (`404` if unseen); creates an unpublished KB draft from the latest public resolution note (excluding internal notes) |
| PUT /api/cases/{id}/hazard | owning department agent on a change or incident; records likelihood × severity (1–5 each) and enforces a resolution note for critical scores (≥ 16) |
| POST /api/cases/{id}/subcases | owning department agent; spawns an independent child case linked via `caused_by` |
| GET, POST /api/cases/{id}/presence; GET /api/cases/{id}/events | owning department agent (`404` if unseen); privacy-safe viewing/replying collision presence and SSE stream (`text/event-stream`, opaque actor/activity only) |
| GET /api/tasks | ready tasks of the caller's departments, named approvals limited to eligible decision makers |
| GET /api/approval-cover | caller's current and future arrangements |
| PUT /api/approval-cover | set or replace own cover in one department |
| POST /api/approval-cover/{id}/revoke | revoke own cover, 404 for unknown, replaced or another agent's id |
| GET, POST /api/knowledge; PUT /api/knowledge/{id}; POST /api/knowledge/{id}/feedback | any (`GET ?all=true` or `?stale=true` for review-due articles: staff); department staff or admin; any tenant user votes helpfulness once (updatable) |
| GET, POST /api/flows; DELETE /api/flows/{id} | any (`GET ?all=true` for unpublished: staff); department staff or admin (acyclic guided troubleshooting decision trees of at most 200 nodes; replacing a key another department holds needs a member of it or an administrator, else `403`); DELETE: admin |
| GET /api/search (`q`, `limit`) | any; PostgreSQL `tsvector` search over active catalogue items, published knowledge articles and full-visibility cases (never leaking restricted subjects) |
| POST /api/cases/triage | any; local PostgreSQL `tsvector` suggestion of matching catalogue item, knowledge articles, and similar visible cases with latest public fix note (never leaking restricted cases or internal notes; zero external LLM call) |
| GET, POST /api/macros; PUT, DELETE /api/macros/{id} | staff (own departments or admin); department staff or admin (DELETE: admin) |
| GET, POST /api/runbooks; DELETE /api/runbooks/{id}; POST /api/cases/{id}/runbooks/{key}/apply | staff (own departments or admin; replacing a key another department holds needs a member of it or an administrator, else `403`); DELETE: admin; owning department agent attaches reusable checklist/approval steps to an active case (`404` if unseen) |
| GET, POST /api/connectors; DELETE /api/connectors/{id}; GET /api/cases/{id}/connectors/runs; POST /api/cases/{id}/connectors/{key}/run | admin (register/list/delete HRIS/ERP/CRM/IdP/iPaaS connectors with encrypted signing secret shown once); owning department agent (`404` if unseen; department allow-list, `confirm_restricted: true` for restricted cases, idempotent HMAC-SHA256 signed run log) |
| POST /api/mcp | any authenticated caller (JSON-RPC 2.0 MCP endpoint: `initialize`, `ping`, `tools/list`, `tools/call` for `get_blueprint`, `search_esm`, `list_cases`, `get_case`, `suggest_triage`, `create_case`; strictly preserves forced RLS, `cases::load()`, restricted-case `404`s, rate limits and audit logging) |
| POST /api/assist, /api/assist/{id}/feedback | any; the asker |
| POST /api/documents/extract, /api/documents/extract/upload | staff (`upload` takes a file in base64, at most 1,499,000 bytes) |
| GET /api/analytics/summary, /api/analytics/process, /api/analytics/trends, /api/analytics/export, /api/analytics/language-parity | staff, own and (admin) unrestricted departments (`trends` accepts `days`/`bucket`; `export` outputs `csv` or `json`; `language-parity` suppresses groups with `< 5` cases) |
| GET /api/audit (`after`), /api/audit/verify, /api/audit/anchor | admin (`anchor` returns the current hash-chain tail checkpoint for external WORM anchoring; entries about restricted departments' cases are redacted for non-members, §6.10) |
| GET /api/compliance/dsar/{subject} | admin (exports subject's visible cases and public comments only; omits restricted cases outside the caller's departments without counting them, and lists those departments in `restricted_departments_omitted`; audited) |
| POST /api/compliance/rotate-secrets | admin (re-encrypts tenant webhook, federation peer, and connector signing secrets under `ESM_SECRET_KEY`, reading legacy plaintext or `ESM_SECRET_KEY_PREVIOUS`; audited) |
| POST /api/channels/email | machine peer (`svc`), parsed JSON |
| POST /api/channels/email/raw?catalogue_key=… | mail gateway (`svc`), MIME bytes and `X-ESM-Sender` |
| POST /api/channels/email/replies/claim | originating gateway |
| POST /api/channels/email/replies/{id}/delivered | originating gateway |
| POST /api/channels/slack/command | Slack signature (`create <catalogue_key> <subject>`, `status <number>` for own requests, or lexical suggestions) |
| POST /api/channels/teams/command | Microsoft Teams outgoing webhook HMAC-SHA256 signature (`create`, `status` or lexical suggestions returning an Adaptive Card; off unless `ESM_TEAMS_SIGNING_SECRET` and `ESM_TEAMS_TENANT` are set) |
| POST /api/channels/chat/handoff | any authenticated user; converts a multi-turn conversational intake transcript into a case under the `chat` channel (supports `Idempotency-Key`) |
| GET, POST /api/federation/peers; DELETE /api/federation/peers/{id} | admin (allow-listed cross-entity peers; signing secret shown once) |
| GET /api/cases/{id}/federation; POST /api/cases/{id}/federate | owning department agent (`404` if unseen; `co_own`, `warm_transfer` pauses local SLA, or `child`; excludes internal notes; requires `confirm_restricted: true` for restricted cases) |
| POST /api/federation/inbound | per-tenant peer HMAC-SHA256 signature (`X-ESM-Tenant`, `X-ESM-Peer`, `X-ESM-Federation-Timestamp`, `X-ESM-Federation-Signature`); runs strictly under forced RLS and idempotently creates or syncs the local federated case |
| GET, POST /scim/v2/Users | admin |
| GET, PUT, PATCH, DELETE /scim/v2/Users/{id} | admin, DELETE deactivates the user |

### Traffic and retries

Set `ESM_READS_PER_MINUTE` and `ESM_WRITES_PER_MINUTE` to positive integers on every replica
to override the limits (§7.5a). On 429, wait at least the number of seconds in `Retry-After`.

Set `ESM_ADMIN_IP_ALLOWLIST` to a comma-separated list of IPv4/IPv6 addresses or CIDR blocks to
restrict to trusted networks (`403` otherwise; invalid entries fail closed at startup; off when unset):

- whoever calls them: `/scim/*`, `/api/audit*`, `/api/compliance/*`, `/api/federation/peers*`,
  `/api/connectors*`, `/api/webhooks*`, `/api/assets/sync` and `/api/channels/email*`;
- every operation that needs an administrator, wherever it is (configuration export and import, AI
  policy, settings, retention and so on), including an administrator writing the flows, runbooks or
  macros of a department they do not work in.

The address judged is the connecting peer's. `X-Forwarded-For` counts only when that peer is listed
in `TRUSTED_PROXIES` (comma-separated addresses or CIDR blocks), read from the right past further
trusted proxies; `X-Real-IP` is never read. Behind the web UI or any reverse proxy, list the
proxy's address in `TRUSTED_PROXIES`, or the proxy itself is what the allow-list judges. The web
UI's server must then send the browser's address in `X-Forwarded-For`.

Send one optional `Idempotency-Key` header (1–128 visible ASCII characters without spaces)
on POST /api/requests, POST /api/channels/email, PATCH /api/cases/{id}, or POST to a case's
comments or tasks/{key}. Use a fresh random key per intended write. For 24 hours after success,
the same tenant and subject can retry the same operation, target and decoded JSON input to receive
the original success with `Idempotent-Replayed: true`. Object field order is immaterial.
The service checks access again. An erased case returns 404 until expiry. Different input or
a different operation with that key returns 409. Invalid keys return 400. Other operations
provide no key-based replay guarantee.

### Case links and assets

Both removals require an administrator in the owning department. Use the ids and relation
returned by the case detail. Each link's `can_unlink` reports access from this end only.
The service checks holds separately. Both DELETE operations take no body
and return 200 with an empty object after removal. Unseen cases return 404, insufficient
permissions return 403, and missing or protected associations return 422 without identifying
a held case. Repeated additions succeed without another audit entry.

Editing an asset (`PUT /api/assets/{id}`) requires administrator access and accepts the same
fields as registration plus an optional `retired` boolean (preserved when omitted). It keeps
the asset id and existing case attachments, refuses duplicate tags with 422, returns 404 for an
unknown id, and returns 200 with an empty object without another audit entry when nothing
changes. Attaching a retired asset returns 422. `GET /api/assets` omits retired assets unless
an administrator passes `all=true`.

Editing a webhook (`PUT /api/webhooks/{id}`) requires administrator access, validates the URL
and event list, keeps the existing signing secret without returning it, drops undelivered
outbox events for unsubscribed event kinds, returns 404 for an unknown id, and returns 200
with an empty object without another audit entry when nothing changes.

### Case retention

Send `department` (key) and `retention_days` (1–36500, or 0 to disable). GET /api/departments
includes the current value. Only administrators in the owning department see `legal_hold` on
case detail. Set it with `{"legal_hold":true}` or release with `{"legal_hold":false}`.
Erase requires `{"number":123}` matching the case number to confirm permanent deletion.
An ineligible case returns 422. Normal visibility checks apply before these operations (§7.2).

### Approval cover

Workflow steps of kind `approval` accept an optional `approver`, or an optional `approvers` pool
and `quorum` count (`>= 1`) for N-of-M parallel quorum approvals (alongside chained conditional
approval steps via `depends_on` and `when`). Case tasks include `approver`, `approvers`, `quorum`,
`approvals_count`, `voters`, and `can_decide` (eligibility for a ready approval, rechecked at
decision time; voters cannot vote twice and a single rejection immediately rejects the step).
Write access is still required.
To arrange cover send `department` (key), `deputy`, optional `starts_at` (defaults to now) and
`ends_at` (after the start and in the future). Use RFC 3339 timestamps with offsets. The response
includes a new `id`. Approver and deputy are nonblank subject ids of up to 200 characters without
surrounding whitespace. The deputy must differ from the caller. There is no directory lookup.
Membership is checked against the acting agent's claims.

### Notifications

Each inbox entry has `id`, `case_id`, `case_number`, `kind`, `state`, `created_at` and `read`. The state
records the new priority or status, or the SLA target (`response` or `resolve`). Other entries have null
state (including `case.mentioned`, created when an owning agent writes `@username` in a comment; `inbox_for`
delivers it only to mentioned users who belong to the case's department). The list and unread count use the same audience rules (§6.14). Opening a case leaves its entries
unread until the reader acknowledges them. New arrivals can shift the page boundaries.

### Email gateway

Post the original message bytes with the gateway-verified bare address in `X-ESM-Sender` and the destination
catalogue key in the query. Use a stable gateway subject. The sender must match one active SCIM email
address. The SCIM user name identifies the requester. Use bare ASCII mailboxes, one Message-ID and
no more than 100 identifiers per thread header. The body must contain text. Success returns `id` and `number`, including
on retries. Ignored automatic mail returns 204. On a resolved email thread, brief gratitude replies (`en`/`cy`/`fr`) append a comment without reopening the case, while substantive follow-ups reopen it to `in_progress`. Unknown or conflicting threads, replays of erased mail and replies referencing erased mail return 404. The older parsed
JSON endpoint creates independent cases and does not support threading.

For an email conversation, case detail sets `can_email` for owning agents. Set `email_reply: true` on a
public comment to queue it. A gateway posts to claim one reply for five minutes. An empty queue returns
204. Otherwise the response contains `id`, `to`, `body`, `message_id` and `in_reply_to`. Send as plain text
with the supplied identifiers enclosed in angle brackets and `Auto-Submitted: auto-generated`. Use the
same Message-ID on retries. Collection pauses if the mailbox is deactivated or becomes ambiguous.
Acknowledge the id after delivery. A lost acknowledgement can cause redelivery. The attempt limit of
§6.3c applies to the built-in Graph worker; a gateway using this API decides for itself when to stop.
