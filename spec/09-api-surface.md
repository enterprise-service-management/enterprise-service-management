## 9. API surface

JSON over HTTP; errors are RFC 9457 problems. `/_health/live`, `/_health/ready` and `/_health/startup` are open.

Cases and ready tasks take `limit` (1–200, default 200) and `offset` (default 0). Assets and published
articles use the same parameters with a default and maximum of 500. Offsets count only visible rows.
For the audit log, pass the last sequence number as `after` for up to 200 further entries.

A working SLA calendar can include `holidays`, an array of local dates in YYYY-MM-DD format. Missing
or empty means no exclusions. Saving a policy replaces its calendar.

| Method and path | Who |
| --- | --- |
| GET /api/me | any |
| GET, POST /api/departments | any; admin |
| GET, POST /api/workflows | any; admin |
| GET, POST /api/catalogue | any; admin (`GET ?all=true`, with inactive items: admin) |
| GET, PUT /api/sla-policies | any; admin |
| GET, POST /api/assets | staff; admin |
| GET, POST /api/webhooks; DELETE /api/webhooks/{id} | admin |
| POST /api/requests | any |
| GET /api/cases (`status`, `queue`, `mine`) | visible cases, at most 200 |
| GET, PATCH /api/cases/{id} | §7.2 |
| POST /api/cases/{id}/comments, /links, /assets | §7.2 |
| POST /api/cases/{id}/tasks/{key} | the task's department |
| GET /api/tasks | ready tasks of the caller's departments |
| GET, POST /api/knowledge | any; department staff or admin |
| POST /api/assist, /api/assist/{id}/feedback | any; the asker |
| POST /api/documents/extract | staff |
| GET /api/analytics/summary, /process | staff, own and (admin) unrestricted departments |
| GET /api/audit (`after`), /api/audit/verify | admin |
| POST /api/channels/email | machine peer (`svc`) |
| POST /api/channels/slack/command | Slack signature |
| /scim/v2/Users, /scim/v2/Users/{id} | admin |
