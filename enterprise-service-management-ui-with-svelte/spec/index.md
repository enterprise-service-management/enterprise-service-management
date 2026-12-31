# Web UI specification

The request and case forms reuse the same idempotency key on unchanged retries of submissions,
updates, comments and task decisions. Keys are held only in the current page. The proxy relays
Retry-After and Idempotent-Replayed. The portal's chat hand-off sends `messages` of `{sender, text}` (the latest
100), as the service requires. Signed-in users can open a role-filtered `Ctrl+K` / `Cmd+K`
command palette (using Lily's `Command` component) from the top bar.

## Built

| Route | What it does |
| --- | --- |
| `/signin` | Ask for an emailed link; OpenID Connect and SSO buttons when enabled; sign out |
| `/verify` | Redeem the emailed link and start the session |
| `/` | Assistant (suggestions, "did this help"); catalogue grouped by department |
| `/request/[key]` | Form from the item's fields; `when` visibility; hidden fields not sent; 422 per field |
| `/cases` | List, 50 to a page; quick pills (`All`, `My Work` (assigned to the caller, `assigned=true`), `Incidents`, `Requests`, `Problems`, `Changes`), filters for status, kind, queue, own requests, assigned to me, and inline triage (Take, priority, status) for owning-department staff; column sorting is within a page |
| `/cases/[id]` | Halo-inspired case workspace built with Lily components (breadcrumb, pill quick-action toolbar, kind-prefixed record code badge, teal chevron stage pipeline, section jump bar, avatar-headed activity cards), details, form answers, status change, assignee and priority (owning department), major incident toggle and child-case broadcast (for incidents), agent macro picker and atomic resolve with resolution note, tasks (approve, reject, done), comments (internal for the owning department, optional email reply on raw email cases), change scheduling for changes (owning agents; overlaps on shared assets are listed, and those the service only counts, `hidden_asset_overlaps`, are included in the total and said to be unseen), assets and links (owning agents add them, administrators in that department confirm removal of attachments and outgoing links), handles the tasks-only answer for restricted cases, attachments (up to 1,499,000 bytes, the limit the service enforces), AI action proposals (whoever proposed one may reject it but is not offered to approve it, and is told a colleague must), collapsible access inspector ("Who can see this case"), requester satisfaction rating. Owning administrators manage legal holds and confirm permanent erasure of terminal cases |
| `/notifications` | Top-bar unread count and inbox, 50 entries per page with case links, refresh and individual read acknowledgement |
| `/tasks` | Ready tasks of the caller's departments, with paused deadlines and named approvals marked |
| `/tasks/cover` | Schedule, replace and revoke own approval cover by department, with local date and time inputs |
| `/knowledge` | Read published articles and vote whether they helped; department staff and administrators add, edit, set review dates, filter the review-due stale queue, and unpublish or republish articles. Emptying the review date or a translation on an edit sends `null`, which clears it; emptying a catalogue item's translation on `/admin/catalogue` sends `""` |
| `/insight` | Figures per department (including satisfaction average when at least 5 responses exist), assistant counts, status-change bottlenecks, time-series volume/breach trends, cross-department task handoff latency, and CSV/JSON export (staff; links to `/api/proxy/api/analytics/export`) |
| `/documents` | Paste text, show extracted fields (staff) |
| `/admin` | List and add departments, install built-in department starter packs (IT, HR/SML, Facilities & Estates, Finance, Legal/FOI), and set or disable automatic case erasure for own departments with confirmation |
| `/admin/workflows` | Step editor: key, title, department, work or approval with optional approver id, depends-on, conditions, due hours; publishes a new version |
| `/admin/catalogue` | Item editor: form fields with conditions, routing rules, workflow, priority, active; lists inactive items so they can be reactivated; confirms deletion of unused items |
| `/admin/sla` | List and set policies, with optional working hours and local holiday dates |
| `/admin/assets` | List (including retired), register, edit (including site, building, maintenance window and physical access clearance), retire, reactivate assets (ordered by tag) and view visible cases attached to an asset |
| `/admin/macros` | List, add, edit and delete department agent macros / canned responses |
| `/admin/schedules` | List, add and delete scheduled requests, answering the catalogue item's form (`when` visibility, 422 per field) as on `/request/[key]`; run what is due and say how many cases the service reports as `triggered` and, as an error, how many schedules `failed`. Each row shows its state: active, done (a one-off that ran) or switched off (the service could not open its case; the audit log says why, and it is added again after a fix). An inactive row has no next run |
| `/admin/runbooks` | List, save and delete department runbooks; each step may have due hours |
| `/admin/webhooks` | List, add (secret shown once), edit and remove webhooks, offering every event the service accepts (`case.satisfaction.low` included) |
| `/audit` | Entries (200 at a time) and chain verification (administrators). The subject access export names the restricted departments it did not search (`restricted_departments_omitted`), without counting their cases. Entries the service redacts (restricted departments the administrator is not in) show as withheld, and a tail anchor with a `null` hash says it is withheld, not that the chain is empty |

Knowledge, ready tasks and the asset register show 50 rows per page with previous and next links, which keep the
list's filters.
While an owning agent has a case open, the page posts its presence on opening, when the activity changes between
viewing and replying, and every 20 seconds: never for each keystroke. Posting stops while the tab is hidden or after
3 minutes without keyboard, pointer or touch input, and resumes when the person returns: every request renews a direct
OpenID Connect session, so an unused tab must not defeat idle sign-out (the BFF library cannot leave one request out of
renewal).
Attachments: the delete button is offered only to an administrator of the owning department, whoever uploaded the
file, as the service decides.
Similar cases: when the triage answer says `semantic_enabled`, its `semantic_duplicates` are listed as "Similar
wording", with the note that words are compared, not meaning. `/admin/ai` calls the switch the same.
AI assist: output the service marks `truncated` carries a warning that it is cut off; a refusal, such as an empty
reply, shows as the page's error with no output. Each file shows its `scan_status` (`unscanned` as "not scanned for malware"); the page
does not claim that every file was scanned.
The case page suggests the first 500 active assets and active provisioned users, and accepts any
registered tag or subject id.

Changing case id clears drafts for the previous case, including notes on tasks with the same key.
Case list filters follow the URL when moving through browser history.

## Security

- Sign-on is [root spec §7.2a](../../spec/07-non-functional-requirements.md). The browser holds only `__Host-mxi_*`
  cookies (`httpOnly`, `Secure`, `SameSite=Lax`): the authentication service's session id and its CSRF token, or
  the id of a direct OpenID Connect session. No access token reaches the browser.
- A refused or ended session clears the cookies and says why on `/signin`. A sign-on service that cannot answer is
  a `503`, never "signed out".
- `/api/proxy/*` injects the bearer; drops the browser's `Authorization`, cookies and forwarding headers; sends the
  browser's address, as this server sees it (SvelteKit `getClientAddress`), as the only `X-Forwarded-For` value,
  and answers 500 if it cannot tell; refuses cross-site writes; forwards only `/api/…` except `/api/channels` (so never SCIM); limits bodies to 2 MB.
- Strict CSP and the security headers of the sibling portfolio UI.
- Which buttons and links show is a convenience. The service decides access.

## Not built

- A shared (Redis) store for direct OpenID Connect sessions; a demonstration mode.
- Languages other than English.
- The case to link is picked from the case list, so from the first 200 cases it returns.
- Charts or a drawn process map (insight is tables).
- No table export. Only the case list has filters.
- An unsaved-changes warning in the editors.

## Tested

Unit (`tests/unit/`): conditions, form payload, editor request bodies, case actions, proxy guard, and the OpenID Connect client, sessions, cookie names and authentication-service calls.
Browser
(`tests/e2e/`): against stand-ins only. The stand-in service refuses (501) a write it has no handler for, and (422)
one that the service's `openapi.json` does not describe or whose body does not fit it; any such refusal fails the test
that caused it. Its answers are not checked against the contract. The browser tests run with axe (WCAG 2.2 AA rules) on every page in light and dark, and a
check for CSP violations. The container image builds and serves `/signin` with its security headers (checked by
hand, 2026-12-28). By hand: sign-on against the real authentication
service and Keycloak. Not tested: other browsers, narrow screens.
