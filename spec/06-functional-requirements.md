## 6. Functional requirements

Delivery state is in [§14](14-implementation-status.md).

- **6.1 Catalogue.** One list of active items across departments; forms validated by the server, all problems at once.
  An administrator may also list inactive items, to reactivate them.
  An administrator creates, replaces and deletes unused items. Deleting an item belonging to a
  restricted department also requires membership in that department; items referenced by cases
  cannot be deleted and must be marked inactive instead.
- **6.2 Self-service.** A plain-language question returns matching articles and catalogue items. The asker says whether
  it helped. The question text is not stored.
- **6.3 Case management.** Portal, email (parsed or raw mail from a machine peer), Slack slash command and Teams outgoing
  webhook intake. A chat sender is a provisioned person only when exactly one active user's SCIM `externalId` is the
  platform's id for them (the Slack `user_id`; the Teams `aadObjectId`, else `from.id`). Display names and handles
  are never matched; an unmatched sender is recorded as `slack:<id>` or `teams:<id>`. Routing
  rules choose queue and priority; the first match wins. Lists are ordered by priority, then resolution target.
  The list is read in pages of up to 200 (`limit`, `offset`); a case that changes priority between two pages may be
  seen twice or missed.
  The owning department sets the assignee (a user id) and priority. Staff can list active
  provisioned users' user names and display names (up to 500 per page) to pick an assignee;
  unprovisioned subject ids remain accepted. A new priority sets new targets, counted from when
  the case was raised; a finished case keeps its priority. A patch must change at least one value. Repeating current values
  does not count as a response, reset a target or create an audit entry.
  Ready tasks are paged by due time (undated last), case number and step position. Assets are paged
  by tag and published knowledge by title then id. Changes between requests can shift page boundaries.
  A file on a case is deleted only by an administrator who works in the owning department; uploading it gives no
  right to delete it (see also legal holds, §6.15).
- **6.3a Email conversations.** A gateway authenticates the sender before submitting raw mail. The single
  From address must match that sender and exactly one active provisioned user. Decode the subject and first
  text body, converting HTML to text. Ignore attachments. Ignore automatic responses, bounces and list mail.
  A fresh Message-ID with no thread headers opens a case. Replaying the id has no further effect. In-Reply-To or References must
  identify a single known case of this requester, address and gateway. Append a public requester comment
  without changing the original request. Never thread on a subject or case number.
  An owning agent may explicitly queue a public comment as a reply on such a case. Only the original gateway
  can collect it, addressed to the original mailbox while still uniquely mapped to the active requester.
  Send just the comment. Never send an internal note or follow Reply-To. Delivery is at least once.
- **6.3c Microsoft Graph mailbox.** The built-in worker is a gateway. It takes a message only when the
  first `Authentication-Results` header says DMARC passed for the sender's domain; a message with no such
  result, or any other verdict (`bestguesspass` included), is refused as below. This rests on the mail
  service putting that header above anything the sender wrote. Automatic mail is ignored as before. The
  worker sends each reply as a MIME
  message, the only form in which Graph takes `In-Reply-To`, `References` and `Auto-Submitted`. A reply
  Graph refuses (status 400, 413 or 422) is logged and tried again; after five refusals it is marked failed,
  audited as `email.delivery_failed`, never offered again and no longer pending, and the other replies go
  out. Any other failure to send stops the sweep and counts against no reply. An incoming message the
  service refuses is logged, marked read and given the category `ESM refused`, so that it cannot hold up
  the queue. One that fails for another reason stays unread, as does every one that cannot be taken while
  the mailbox's catalogue item is missing or inactive.
- **6.3b Safe retries.** Portal submissions, parsed mail, case updates, comments and task
  decisions accept a caller-supplied idempotency key (§9). Concurrent copies have a single
  committed outcome. Retries do not repeat audit events, notifications, replies or webhooks.
  A failed write leaves the key available. Raw mail continues to use Message-ID.
- **6.4 Workflows.** Publishing makes a new immutable version; open cases keep the tasks they started with. A workflow
  has at most 100 steps and no cycles.
- **6.5 Approvals.** An approval is decided by an agent of the step's department who is not the requester. Rejection
  ends the case. An approval step may name one approver by subject id. Only that agent and their
  current deputy may decide it, both subject to the department and requester checks above. Unnamed
  steps remain open to the whole department except the requester. The named approver is fixed at
  request time. Each agent can arrange one period of cover per department they work in, effective
  from the start inclusive until the end exclusive. Replacement and revocation take effect immediately.
  Cover includes outstanding approvals and cannot be passed on. It grants no extra case visibility.
  The audit records the person who acted and, for a deputy, the named approver.
- **6.6 SLAs.** Per department and priority, in clock time or a working calendar (IANA zone, Monday to Friday).
  Administrators can exclude public holidays by listing local dates in each calendar. They apply to deadlines
  and to the calculation of working time waited. There is no automatic holiday feed.
  A warning at a set share of the time and a breach at the deadline are each recorded once, audited and published.
  While a case is waiting nothing runs out; when it resumes, targets that were still ahead move on by the working time
  waited, including fractions of a minute. The limit on policy minutes does not cap a wait. A new priority
  applies its own calendar to completed waits, leaving already expired targets expired. Waits completed before
  this change retain their stored whole-minute credit. Task deadlines use clock hours. A ready task
  still within its deadline pauses until the case resumes or the task finishes. For a step released during
  a wait only time since release counts as paused. Analytics include waiting.
- **6.7 Records and assets.** A case links to another as relates_to, caused_by, duplicate_of
  or resolved_by. Only people who can see both cases see the link and both numbers. Agents
  of the originating department may add an outgoing link with more than task-only access
  to its target. Removing it also requires administrator access and leaves other relations
  and reverse links intact. Administrators register and edit assets by tenant-unique tag, name,
  kind and optional owner. Editing preserves the asset id and existing case attachments. Owning
  agents attach by tag. Only administrators in that department may detach by id. Detaching leaves
  the asset and its other attachments intact. Administrators may retire and reactivate assets;
  retired assets cannot be attached to new cases, while existing attachments remain, and
  administrators may list retired assets with `all=true`. Staff can list visible cases attached to
  an asset (paged up to 200, using the same visibility and restricted-subject rules as the case
  list). A legal hold protects
  all links and asset attachments
  on the held case (§6.15). Audit each addition and removal once, recording both ids and,
  for links, the relation.
- **6.8 Integrations.** An administrator adds, edits and removes webhooks; the signing secret is
  shown once and kept on edits. Removal drops undelivered events, and editing drops undelivered
  events for unsubscribed event kinds while redirecting remaining pending events to the updated URL.
  Signed outbound webhooks (Standard Webhooks) for case, task, approval and SLA events, carrying
  ids only. An event still undelivered after ten attempts is given up and audited as
  `webhook.delivery_failed` against the webhook, with its kind and attempts. SCIM 2.0 user provisioning: create, list in
  pages with a true total, replace (PUT) and change (PATCH add, replace and remove) of the user name, external id,
  display name, one email, active, languages, department, location and manager, the last two of the enterprise
  extension included. Other attributes are ignored. A replacement clears what it leaves out, except `active`.
- **6.9 Document processing.** Fields are read from the text of invoices and HR forms by patterns; each value names its
  line. Nothing is stored. An uploaded file, here or as an attachment, is
  at most 1,499,000 bytes. A PDF's text is read from its
  pages, compressed or not, within limits (1 MiB unpacked per stream, 512 streams, 50 pages); over the stream limit
  nothing is read. Where the text holds no field, and a sidecar is configured, the document is sent to it.
  `ESM_OCR_URL` names the operator's OCR sidecar. That one URL may be on a loopback or
  private address and use plain HTTP; no other host is reached and no redirect followed. In production, plain HTTP
  to a public address is refused (`502`, `ocr_insecure`).
- **6.10 Audit.** Every change, and each read of a restricted case by anyone but its requester, appends to a per-tenant
  hash chain that can be verified. Administrators read the log, but who did what on the cases of a restricted
  department, erased cases included, is for its members: to others, an entry about such a case, its files, drafts
  or other records has the actor `[restricted]` and the detail `{"redacted": true}` (their own actions excepted).
  The departments an entry is about are recorded beside the log; the stored log and its chain are not changed, and
  verification covers all of it. An entry about a restricted case carries a random `salt`, hashed as part of its
  detail and returned beside it, so a hidden entry cannot be recovered by trying values against its hash. An entry without one (written before this rule, or
  before the department was restricted) also has no `hash` or `prev_hash` shown to non-members, nor do the entries
  after it up to the next salted hidden entry, and `anchor` then gives no `tail_hash`.
- **6.11 Access.** See §7.2. Owning department agents, and administrators for unrestricted cases,
  can inspect the visibility rules in effect on a case (owning department, requester, restricted
  status, task departments and their scope, and active approval cover for named approvals).
  Inspecting a restricted case is audited as a read.
- **6.12 Knowledge.** A department's staff (or an administrator) write, edit, unpublish and
  republish its articles; everyone in the tenant may read published articles. Unpublished articles
  are omitted from self-service suggestions and visible only when staff or administrators request
  `all=true`. An unpublished article of a restricted department, and its attachments, can be read
  or changed only by members of that department; to anyone else, administrators included, it does
  not exist. A draft made from a case records that case. Erasing the case (§6.15) erases the draft;
  an article already published was reviewed by a person and is kept.
  In an edit, a review date or translation left out is kept; `null` or blank clears it.
- **6.13 Analytics.** Per department: totals, open, breaches, median and 90th percentile resolution time,
  and requester satisfaction averages (1–5 rating submitted once by the requester on a resolved or closed case,
  suppressed as null whenever a department has fewer than 5 responses, and never exposed individually);
  assistant outcomes; a directly-follows map of status changes ordered by median wait. A department's
  hand-off time runs from the moment its step became ready to its completion. Trends count a case as opened,
  resolved and breached (its first breach) each on the day that happened, within the window asked for.
- **6.14 Notifications.** The in-app inbox starts with events after installation. The requester and owning
  department see case creation, status and priority changes and other people's public comments, including
  email replies. Internal notes generate nothing. A new assignee is notified only if in the owning department.
  The owning department sees SLA warnings and breaches. Ready work and approvals go to the step's department,
  excluding the requester for approvals. Named approvals go only to the approver and their current
  deputy. Membership and cover are checked at read time. Administration alone grants
  no notifications. A person qualifying twice sees one entry.
  Entries show a timestamp, event and case number linked to the usual case view. No subject, comment,
  task title or form data appears. Marking an entry read affects only the caller and is idempotent.
- **6.15 Case retention.** Only an administrator who also works in the owning department can set
  its retention period, place or release a legal hold, or explicitly erase a case. A hold keeps the case's files: none can be deleted (`422`) until it is released. A hold can be
  placed at any stage. It blocks manual and scheduled erasure of that case and preserves its links
  by also blocking erasure of directly linked cases. A pending outbound email blocks erasure;
  one given up as failed does not.
  Only closed, rejected and cancelled cases can be erased. Resolved cases can still reopen.
  Scheduled erasure is off by default. Count full 24-hour days from the final status event or the
  latest comment, whichever is later. A new policy applies to existing cases. Releasing a hold
  does not restart the clock. Explicit erasure bypasses only the waiting period.
  Erasure removes the case and its dependent records (§12) and appends an audit event in one
  transaction. Reads then return 404. Case numbers are never reused.
- **6.16 Configuration promotion.** An administrator exports the tenant's configuration (languages, departments,
  workflows, catalogue, SLA, default SLA and OLA policies, runbooks, guided flows; never cases, people, the audit log
  or secrets) and imports it elsewhere, with a `dry_run` preview. Import creates what is missing and changes what
  differs, departments' names, restrictions and retention periods included (only a member of a department can change its
  retention period, as in §6.15); a field a department leaves out keeps its value, and the
  summary counts the departments created or changed. Only a member of a department can lift its restriction
  (`422` otherwise). A bundle is checked as the ordinary routes check what it holds, references included; one fault
  refuses the whole bundle (`422`). A preview on a new tenant works and leaves nothing behind.
- **6.16 AI assistance.** Off unless an administrator enables a tenant policy (§12). Owning-department
  staff may ask the provider for a triage hint, summary, reply draft or knowledge draft about one case.
  The answer is never passed off as finished when it is not: a reply the provider cut off at its length
  limit is returned with `truncated` true, and an empty reply is an error (502). The request is audited
  once the provider has answered, whatever it answered, because it then has the case text. The length
  asked for is `ESM_AI_MAX_TOKENS` (1 to 100000, default 500). In production the provider URL must be
  `https`: an `http` one is refused when saved and, if already stored, when used.
  An approved priority or assignee change follows the rules of §6.3: targets are recalculated, the change
  is audited as `case.priority_changed` or `case.assigned`, and a finished case keeps its priority.
  Nobody approves an AI action they proposed themselves (403); they may reject it. So a department needs
  a second agent to act on a proposal. The policy audit entry records the provider URL, without any user
  name, password, query or fragment, and whether this change moved it.
  Action proposals are not connected to the model: a person, or a client of the API, writes each one, and
  nothing turns a provider's answer into a proposal. `max_actions_per_day` limits proposals in any 24
  hours. It does not limit, or count, calls to the provider.
  An approved `draft_kb` draft records its case, so §6.12 and §6.15 hold for it too.
  An approved `comment_draft` is a comment the approver writes: it is audited as `case.commented`, its
  mentions are delivered and, if public, it is a first response.
- **6.17 Scheduled requests.** An administrator schedules a catalogue item to be opened once or every so many
  days; due schedules run every 30 seconds or on demand. Each schedule succeeds or fails on its own. A
  schedule that is refused (its item is gone or inactive, its answers no longer fit the form, or something the
  item needs is missing) opens nothing, is switched off and is audited as `schedule.failed` with the reason;
  an administrator removes it and adds it again. A fault that may pass, such as a database error, leaves it
  on for the next sweep.
- **6.18 Intake that answers with its refusal.** The MCP `create_case` tool and the Slack and Teams
  `create` commands reply with an explanation when a case cannot be opened. They open the whole case, with
  its tasks and audit entry, or nothing.
- **6.19 Critical hazards.** A case whose hazard likelihood times severity is 16 or more becomes resolved
  only with a resolution note. Finishing its last task leaves it `in_progress` for an agent to resolve with
  the note, and a broadcast that resolves linked cases passes over it.
- **6.20 Merged and finished cases.** Merging skips the duplicate's unfinished tasks. Finishing a step on a
  case that is closed, cancelled or rejected never changes its status.
- **6.21 Status changes.** A merge, a reopening by email and a warm transfer to a partner (which leaves
  the case `waiting`) change status like any other change: each is recorded in the case's history and
  published as `case.status_changed`. A partner already linked to the case is told of the status before it
  receives the handover.
- **6.22 Federated status.** When the status of a case pushed to a partner changes, the partner is sent the
  new status, with no note or comment. Envelopes for one case arrive in the order they were made: a later one
  waits until the earlier one is delivered or given up after five attempts. A partner whose signing secret
  cannot be opened fails only its own deliveries, which are counted and given up like any other failure. Updates flow from the side that
  federated the case only; a partner's own changes are not sent back.
- **6.24 Similar wording.** When an administrator turns on `/api/settings/semantic` (off by default),
  `POST /api/cases/triage` also lists, as `semantic_duplicates`, visible cases whose wording is close to the
  text. It compares words and parts of words, not meaning: a paraphrase that shares none can score nothing,
  and unrelated requests that share a stock phrase can be listed. No page of the web UI shows the list yet.
