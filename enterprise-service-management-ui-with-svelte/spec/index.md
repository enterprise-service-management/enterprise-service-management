# Web UI specification

## Built

| Route | What it does |
| --- | --- |
| `/signin` | Paste a token; verified by `GET /api/me`; sign out |
| `/` | Assistant (suggestions, "did this help"); catalogue grouped by department |
| `/request/[key]` | Form from the item's fields; `when` visibility; hidden fields not sent; 422 per field |
| `/cases` | List; filters for status, queue, own requests |
| `/cases/[id]` | Details, form answers, status change, tasks (approve, reject, done), comments (internal for the owning department), assets and links read only; copes with the tasks-only answer for restricted cases |
| `/tasks` | Ready tasks of the caller's departments |
| `/knowledge` | Read; department staff and administrators add |
| `/insight` | Figures per department, assistant counts, status-change bottlenecks (staff) |
| `/documents` | Paste text, show extracted fields (staff) |
| `/admin` | Departments: list and add |
| `/admin/workflows` | Step editor: key, title, department, work or approval, depends-on, conditions, due hours; publishes a new version |
| `/admin/catalogue` | Item editor: form fields with conditions, routing rules, workflow, priority, active |
| `/admin/sla` | List and set policies, with optional working hours |
| `/audit` | Entries (200 at a time) and chain verification (administrators) |

## Security

- The token is in an `httpOnly`, `SameSite=Lax` cookie (`__Host-` and `Secure` over HTTPS), read only by the server.
- `/api/proxy/*` injects the bearer; drops the browser's `Authorization`, cookies and forwarding headers; refuses
  cross-site writes; forwards only `/api/…` except `/api/channels` (so never SCIM); limits bodies to 2 MB.
- Strict CSP and the security headers of the sibling portfolio UI.
- Which buttons and links show is a convenience. The service decides access.

## Not built

- Sign-in through an identity provider; token refresh; server-side revocation at sign-out.
- Languages other than English.
- Changing a case's assignee or priority; adding links or assets to a case.
- Screens for assets and webhooks.
- Listing or reactivating inactive catalogue items (the service lists only active ones); deleting anything.
- Charts or a drawn process map (insight is tables).
- Tables other than cases and audit are plain HTML tables; no filtering, paging or export.
- An unsaved-changes warning in the editors.

## Tested

Unit (`tests/unit/`): conditions, form payload, editor request bodies, case actions, proxy guard. Browser
(`tests/e2e/`): against a stub service only, with axe (WCAG 2.2 AA rules) on every page in light and dark, and a
check for CSP violations. The container image builds and serves `/signin` with its security headers (checked by
hand, 2026-12-28). Not tested: the real service, other browsers, narrow screens.
