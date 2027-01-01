# Changelog

## 0.2.0 - 2027-01-01

Not production ready. No independent security review, no load or failover testing, and nothing was tried against live
Microsoft Graph, Entra ID, Slack, Teams, an AI provider, a federation partner or Kubernetes. This version fixes faults
found by a [code audit](docs/audits/2026-12-31.md), security faults among them; which of those are also in 0.1.0 has
not been assessed.

**Before upgrading from 0.1.0:**

- Back up the database and apply the migrations. No upgrade of a production deployment was tested.
- Check the unique indexes on `axa_queue` (axa's `help/upgrading-to-0.31`).
- Production refuses to store integration secrets without `ESM_SECRET_KEY`.
- Set `TRUSTED_PROXIES` on the service if you use the admin allow-list. A UI with `ADDRESS_HEADER` set needs a proxy
  that sends that header.
- The Microsoft Graph mail worker refuses mail without a DMARC pass, which may include mail within your organisation.
- An AI action is approved by someone other than its proposer, and production needs an HTTPS AI provider.
- Slack and Teams callers are matched by platform id, never by display name.
- Only an administrator can delete an attachment.

Fixed `GET /api/config/export` answering 500 for a tenant with nothing configured yet: it now returns an empty bundle.

`/admin/schedules` now reports how many schedules failed to open a case, and shows each schedule as active, done or switched off, with no next run for an inactive one. The reason for a failure is only in the audit log, and a switched-off schedule cannot be switched on again: it has to be deleted and added anew. Tested in the browser against stubbed service answers and by unit tests only.

The case page no longer offers to approve an AI action to the person who proposed it, and says a colleague must approve it; rejecting is still offered. The service refuses such an approval with 403. Tested in the browser against stubbed service answers only.

Fixed a warm transfer setting a case `waiting` without telling anyone. The change is now in the case history and published as `case.status_changed`, and partners already linked to the case are sent it before the handover (the earlier entry that says this is missing is superseded). Transfers made before this are not replayed. Tested against stand-ins, not a live partner.

Fixed an approved AI comment draft skipping what an ordinary comment does. It is now audited as `case.commented`, delivers its `@` mentions and, if public, counts as the first response. It is still not emailed to an email requester, and drafts approved before this are not revisited.

The attachment note states the upload limit as 1,499,000 bytes instead of "1.5 MiB". The page does not check the size itself; the service refuses a larger file. The documents page states no limit.

Saving a change window now counts the shared-asset overlaps the service does not describe (`hidden_asset_overlaps`) in the total, and says how many of them are changes you cannot see. Needs the service change that returns that count. Tested against the mock service only.

The audit page shows entries the service redacts for restricted departments as withheld, and says a `null` anchor hash is withheld instead of showing "(empty chain)". It does not say which department an entry is withheld for, because the service does not say. Tested against stubbed service answers in the browser and unit tests only.

The audit page's subject access export names the restricted departments it did not search (`restricted_departments_omitted`) instead of counting omitted cases. Needs the service change that returns that list; against a service that still returns `omitted_restricted_cases` the page fails to show the result. Tested against the mock service only.

The case page now lists the service's `semantic_duplicates` under "Similar wording", saying that it compares words and not meaning, and `/admin/ai` names its switch the same way instead of "semantic". The matching itself is unchanged: it misses paraphrases and can match unrelated text. Tested against the mock service only.

The case page warns when AI assist output is cut off (`truncated`). An empty reply shows as an error, using the service's own words. Both need the service change that returns `truncated` and refuses empty replies; tested against the mock service only, not with a model.

The case page no longer says every attachment was scanned for malware, and shows an `unscanned` file as "not scanned for malware". This is the web UI part only: whether a file is recorded as `clean` without a scanner is decided by the service. A service that still does so will show `clean`.

The case page offers to delete an attachment only to an administrator of the owning department. It used to offer it to the uploader as well, whom the service refused with 403. This is the web UI part only; the service rule is changed, or not, separately.

Emptying an article's translation now sends `null` (the review date already did), and emptying a catalogue item's translation sends `""`, instead of leaving the field out, which the service reads as "keep". Clearing with `null` needs the service change that treats an explicit `null` as clear; the service at this commit still keeps a `null` field. Tested against the mock service and unit tests only.

The web UI's proxy now sends the browser's address to the service as `X-Forwarded-For` (from SvelteKit's `getClientAddress`), never a value the browser supplied, so the service's address rules can judge the caller instead of the UI server. Deployments must list the UI server in the service's `TRUSTED_PROXIES`, and set `ADDRESS_HEADER` and `XFF_DEPTH` on the UI when a proxy stands in front; the deployment kits do not set these yet. If the address cannot be told the proxy answers 500. The UI's own server-side `/api/me` call does not send it. Tested against the mock service; not tried with the running Rust service behind a real reverse proxy.

The browser tests' stand-in service no longer answers 200 to writes it does not know: an unhandled write is 501, and a write outside the service's `openapi.json`, or whose body does not fit it, is 422; either fails the test. `openapi.json` omits some fields the service takes (knowledge review date and translation, catalogue translation, the `case.satisfaction.low` event), so the stand-in lists them itself until the contract does. The stand-in's answers are still not checked against the contract, and pages no test exercises are not covered.

Paging the asset register no longer drops its kind, site and maintenance filters.

The webhooks page now offers `case.satisfaction.low`, which the service accepted but the page left out. A unit test compares the list with the service source. `openapi.json` still leaves that event out of its enum.

"My Work" (the quick pill and the command palette) now lists the cases assigned to the caller (`assigned=true`) instead of those they raised, and an "Assigned to me" filter was added. It needs the service that accepts `assigned` on `GET /api/cases`; this was tested against the mock service only.

Fixed the Schedules page: it said "Opened undefined scheduled case(s)" (the service answers `triggered`, not `opened`), and it could not send form answers, so items with required questions were always refused. The catalogue item's form now shows there, shared with the request page. Answers on an existing schedule cannot be viewed or edited. Tested in the browser against the mock service.

Fixed saving a runbook whose step has "Due hours", which failed in the browser before anything was sent. Tested in the browser against the mock service.

An open case tab no longer keeps a direct OpenID Connect session alive for ever: presence posts stop while the tab is hidden or after 3 minutes without input. The BFF library (`axa-sveltekit-bff` 0.1.0) cannot exclude a request from session renewal, so the idle period counts from up to 3 minutes after the last input. Tested in the browser with a controlled clock against the mock service; idle sign-out itself was not waited out, and hidden tabs were simulated.

Fixed the case page sending one presence post (a write) for each character typed in a comment, which used up the per-person write allowance so that saving the comment was refused. It now posts on opening, when viewing changes to replying or back, and every 20 seconds. Tested in the browser against the mock service; the rate limit itself was not exercised.

Fixed both Insight export links (CSV and JSON), which left out `api/` and returned 404. Tested in the browser against the mock service; the download itself from the running Rust service was not tried.

Fixed "Open chat case" on the portal, which the service always refused (422): the page now sends `messages` of `{sender, text}`, keeping the latest 100 turns. Tested in the browser against the mock service; not tried against the running Rust service.

**Configuration export and import carry each department's retention period.** Importing a different period erases or keeps cases differently, so only a member of that department may do it (`422` otherwise, and nothing in the bundle is applied). An export therefore cannot be imported into another tenant by an administrator who is not in every department whose period differs.

**The upload limit is now 1,499,000 bytes and is said so**, for attachments and document extraction. The old text said 1.5 MiB, the check allowed 1,500,000 bytes, and the 2,000,000-byte request body refused files near that. The web UI's own wording is not changed by this entry.

**Trends count resolutions and breaches on the day they happened**, not the day the case was opened, including for cases opened before the window. A period's `resolved` can now exceed its `opened`. The summary totals are unchanged.

**Hand-off time now runs from when a step became ready**, not from when the case was opened, so figures for later steps fall. For steps from before this change the time is worked out from the completion of the steps they waited for; the upgrade of existing data was checked by hand on a small seeded database only, and no test covers it.

**Asset sync no longer clears what the source does not send.** Owner, site, building, maintenance window and access clearance are kept when left out or `null`; send `""` to clear one. **A source that relied on omission to clear a value must now send `""`.**

**SCIM keeps people in sync.** PATCH now applies add, replace and remove to the kept attributes, PUT replaces a user, the enterprise extension's department and manager are read, and lists page with a true `totalResults`. A change naming only attributes the service does not keep now succeeds and changes nothing, where it was `422`. SCIM groups are not built, only the `userName eq` filter is supported, and no live Entra ID or other provider was tested.

**Field extraction now reads ordinary, compressed PDFs**, using the `lopdf` library, and sends a PDF in which no field is found to the OCR sidecar, if one is configured. **More documents may therefore reach the sidecar.** Limits: 1 MiB unpacked per stream, 512 streams, 50 pages; the limit is per stream, so a crafted file can still cost a few hundred MiB of memory for a moment. Text in images is not read without a sidecar, and only generated sample files were tested, no live OCR service.

**A file that no scanner has seen is now `unscanned`, not `clean`.** `clean` means the scanner at `ESM_CLAMAV_ADDR` passed it. Unscanned files can still be downloaded. Files stored before this change keep the `clean` they were given, scanned or not. No live ClamAV was tested.

**An article's review date and translation can be cleared.** In `PUT /api/knowledge/{id}`, `null` or blank clears `review_due_at`, `secondary_title` or `secondary_body`; a field left out is kept. **A client that sent `null` to mean "unchanged" now clears the value.** The web UI change that sends these fields is not part of this entry.

**Starter packs work on a new tenant, and every pack item has a service target.** Added targets (working minutes, response/resolve): IT high 30/360, HR high 120/1200, Legal high 480/4800, Facilities normal 240/2400. The figures are starting points, not policy. Re-applying a pack adds the missing targets to a tenant that has it.

**The signed public endpoints are now rate limited.** Slack and Teams commands and federation inbound allow `ESM_SIGNED_REQUESTS_PER_MINUTE` (600) per client address, then `429`. The count is in memory on each replica, so replicas multiply it, and behind a proxy without `TRUSTED_PROXIES` all callers share one allowance.

**Production no longer stores secrets unencrypted.** Without `ESM_SECRET_KEY` or `ESM_SECRET_KEY_FILE`, adding a webhook, federation peer, connector or AI API key in a production-like environment is `422`. **A production deployment without a key must set one before adding these.** Secrets already stored as plain text are not changed until rotated.

**Configuration import now refuses what the ordinary routes refuse.** Unknown workflow keys, departments, kinds and priorities, invalid guided flows, runbooks, service targets and language codes are `422` and nothing is applied. A dry run works on a new tenant and leaves nothing behind. **A bundle that was accepted before may now be refused.**

**Importing configuration now applies changes to existing departments.** A new name or restriction takes effect, a field left out keeps its value, and the summary counts only departments created or changed. Lifting a restriction needs a member of that department.

**A private OCR sidecar now works, and documents no longer go to a public one unencrypted in production.** `ESM_OCR_URL` may name a loopback or private address over plain HTTP; in production a plain HTTP URL resolving to a public address is refused (`ocr_insecure`). Tested with a stub sidecar on loopback, not with a real OCR service. The AI provider URL, which also allows plain HTTP, is not changed by this entry.

**Scheduling a change no longer describes other changes you cannot see.** They are left out of `conflicts.asset_overlaps` and counted in `conflicts.hidden_asset_overlaps`. The web UI does not show the new count yet, so it can report no overlap when there is a hidden one.

**Deactivating someone through SCIM now also stops a token that names them only by object id.** A provider token's `oid` claim (or the claim named by `ESM_OIDC_USER_CLAIM`) is compared with the SCIM `externalId`, and the service warns when a provider sign-in matches no provisioned user. Tested with a locally signed token shaped like Microsoft Entra ID's, not against Entra; the warning is not covered by a test; the deployment guides do not mention the setting.

**Only an administrator in the owning department can delete a file from a case.** The person who uploaded it no longer can. The web UI still shows its delete button to uploaders.

**A legal hold now keeps a case's files.** Deleting an attachment of a held case is `422` for everyone until the hold is released. The web UI still offers the button and shows the refusal.

**The subject-access export no longer tells an outside administrator how many restricted cases a person has.** `omitted_restricted_cases` is gone; `restricted_departments_omitted` lists every restricted department the caller is not a member of, whoever the subject is, and `audit_events_count` leaves out entries on those departments' cases. Existing tests that asserted the count were changed. **The web UI still shows the old field** and needs to show the department list instead. Older export entries in the audit log that recorded the count are hidden from non-members by a migration that no test covers.

**The audit log no longer tells outside administrators who did what on a restricted department's cases.** `GET /api/audit` shows such entries with the actor `[restricted]` and the detail `{"redacted": true}`; the stored log, its chain and `/api/audit/verify` are unchanged. New entries about restricted cases are hashed with a random `salt` (returned beside the detail; a verifier outside the service puts it back into the detail) so their content cannot be guessed from the hash. Older entries, and entries made before a department was restricted, have no salt: for non-members their `hash` and `prev_hash`, those of following entries up to the next salted hidden one, and then `anchor`'s `tail_hash`, are `null`, which the web UI currently shows as an empty chain. Existing tests that read restricted-case entries as an outside administrator now read them as a member. The migration that classifies older entries is not covered by a test; an older entry about a case erased before the upgrade is classified only through the catalogue key of its creation, if that item still exists. Hashes recorded by an administrator before the upgrade can still be used to check a guess.

**Changing a chat display name no longer makes you someone else.** Slack and Teams commands are matched to a person only by a platform id against the SCIM `externalId` (Slack `user_id`; Teams `aadObjectId`, else `from.id`), never by user name or display name. **Deployments whose `externalId` holds no chat id now record those requests as `slack:<id>` or `teams:<id>`**: with Microsoft Entra ID mapping `objectId` to `externalId`, Teams matches and Slack does not. Tested with signed requests made by the test, not against Slack or Teams.

**One department can no longer take over another's runbook or guided flow.** Saving a key that another department holds is `403` unless the caller works in that department or is an administrator.

**A very long guided flow can no longer stop the service.** A flow has at most 200 nodes (`422` beyond), and the cycle check no longer recurses. Flows already stored with more nodes are still served, and cannot be saved again until shortened. The web editor does not state the limit.

An article drafted by an approved AI `draft_kb` action now records the case it came from, so it is erased with that case, like other drafts (this completes the draft-article change below, which noted the gap). Drafts the AI action made before this are restricted but not tied to a case: they are not erased with it, and no backfill links them.

**A draft article made from a restricted case is no longer readable by outside administrators.** Unpublished articles of a restricted department, and their files, are listed, edited and downloaded only by its members. A draft made with "draft article" records its case and is erased with it; drafts made earlier are linked by migration from the audit log. That backfill is not covered by a test, drafts of cases already erased stay. (Drafts made by the AI `draft_kb` action record their case too; see the entry above.)

**The administrator IP allow-list can no longer be passed by a header.** `ESM_ADMIN_IP_ALLOWLIST` now judges the connecting peer, or the address a `TRUSTED_PROXIES` peer vouches for in `X-Forwarded-For`; `X-Real-IP` is no longer read. It now also covers every operation that needs an administrator, including configuration export and import, AI policy, settings and retention, and an administrator writing another department's flows, runbooks or macros. **Deployments behind a proxy must set `TRUSTED_PROXIES`**, and the web UI's server must send the browser's address, or administrators are refused. The deployment kits do not set it, and no live proxy was tested.

Removed four full-text GIN indexes that the service could never use (audit P1-18): under forced row-level security PostgreSQL does not pass `@@` to an index, so each was maintained on every write and read by nothing. A new migration drops them; search reads the tenant's rows, as before, and row-level security is unchanged. Checked with `EXPLAIN` on PostgreSQL 19 as the application role on 5,000 rows per table: the same plans and the same results before and after. Search speed at volume has not been measured. Earlier entries that mention GIN indexes are left as written.

Corrected the description of "semantic" duplicate detection (audit P1-17): it compares wording, not meaning. The spec, code comments and API descriptions now say so, and a test pins the limit. The algorithm, the threshold and the `semantic` names in the API are unchanged; vectors are still stored whether or not the setting is on, and the web UI still does not show the matches. Earlier entries are left as written.

Added `GET /api/cases?assigned=true`, the cases whose assignee is the caller (service side of audit P1-13). The web UI change is separate.

Fixed one unreadable federation secret stopping every partner delivery in the batch (audit P2 list, item 3). That delivery now fails on its own. The same item cites webhooks: a webhook secret that cannot be opened already failed only its own event, so nothing changed there.

Fixed a webhook event being dropped without a trace after ten attempts (audit P2 list, item 2). The last failure is now audited as `webhook.delivery_failed`. Events abandoned before this are not listed, nothing in the web UI shows the entry beside the webhook, and there is no route to send the event again.

Hardened the Microsoft Graph worker's check of who sent a message: it now takes only mail whose first `Authentication-Results` header records a DMARC pass for the sender's domain, and refuses the rest (logged, marked read, category `ESM refused`). Not tried against live Microsoft Graph or Exchange Online. Mail between mailboxes of one organisation often carries no DMARC result, and a domain with no DMARC record gets `bestguesspass`: both are refused, so try this with your own mailbox before relying on it. The HTTP email gateway is unchanged: authenticating the sender remains that gateway's job.

Fixed the Microsoft Graph worker failing silently (audit P0-8). Replies are now sent as MIME, so that the threading headers are allowed; a reply Graph refuses is retried, given up after five refusals and audited as `email.delivery_failed`, without holding back the others; a refused incoming message is logged, marked read and given the category `ESM refused`. A new migration adds the two columns. Tested against a stand-in only, not against live Microsoft Graph. A given-up reply is not shown in the web UI and there is no route to send it again. A message that always meets another error, such as a `500`, is still retried without limit.

Fixed federated status updates being sent once only (audit P1-21). Each later status change of a federated case is now queued for partners with an endpoint, carrying the new status and no note; envelopes for one case are delivered in order. Updates go only from the side that federated the case. Changes made before this are not sent, and a partner without an endpoint still has to be given the payload by hand. Tested against stand-ins, not a live peer.

Fixed webhook subscribers not hearing of merges or of email reopenings (audit P1-6). Both now change status the same way as other changes: the case history records them and `case.status_changed` is published (a merge no longer publishes the unsubscribable `case.updated`). A merged case that was waiting now has its targets moved like any other resumed case. Changes made before this are not replayed. A warm transfer to a federation peer still sets `waiting` without an event.

Fixed a merged case staying alive (audit P1-5). Merging now skips the duplicate's unfinished tasks, and finishing a step on a closed, cancelled or rejected case no longer changes its status. Duplicates merged before this keep their open tasks in the work list until they are completed.

Fixed finishing the last task skipping the critical-hazard resolution note (audit P1-4). Such a case now stays `in_progress` until an agent resolves it with a note, and `resolve_children` on a broadcast no longer resolves it. Cases already resolved without a note are not reopened. The web UI gives no extra prompt after the last task.

Fixed a failed MCP case creation leaving half a case (audit P1-7). The MCP `create_case` tool and the Slack and Teams `create` commands now run case creation in a savepoint. The MCP path is tested; the Slack and Teams paths share the function but their refusal was not tested. Half cases already created are not removed.

Fixed one failing schedule stopping every schedule in the tenant (audit P0-4). Each due schedule now runs in its own savepoint. A refused one is switched off and audited as `schedule.failed`; the others run. `POST /api/schedules/run` returns `failed` beside `triggered`. There is no route to switch a schedule back on: remove it and add it again. The Schedules page does not yet show the failure.

Corrected the description of AI "agentic actions" (audit P1-20). Action proposals are written by a person or an API client; nothing turns model output into a proposal, and `max_actions_per_day` limits proposals, not model calls. Documents only; neither feature is built. The earlier entry below that says "agentic actions" is left as written.

The same person could propose and approve an AI action, and the policy audit entry did not say where case text was sent (withheld audit finding). Approving your own proposal is now refused with 403; rejecting it is still allowed. A department with one agent cannot approve a proposal that agent made. Proposals already approved are unchanged. `ai.policy_updated` now records `provider_url` (without user name, password, query or fragment) and `provider_url_changed`; earlier entries have neither. The web UI still offers the proposer the approve button. The daily limit and who may set the policy are unchanged.

Fixed an approved AI `set_priority` leaving the old deadlines in place (audit P0-3). Approved `set_priority` and `assign_case` actions now use the same code as `PATCH /api/cases/{id}`: targets are recalculated, `case.priority_changed` or `case.assigned` is audited, the case counts as responded to, a finished case keeps its priority (422), and an assignee is at most 200 characters. Cases whose priority was already changed by an AI approval keep their old targets until the priority is changed again. The approved `comment_draft` action still does not record mentions or a first response.

Fixed the AI provider accepting plain HTTP in production (withheld audit finding, AI part). `PUT /api/ai/policy` now refuses an `http://` `provider_url` in production, and a stored one is refused with 422 when used, so no case text is sent. A tenant with such a policy must change it. The OCR sidecar call is separate work. Tested with a production-environment router, not a deployed service.

Fixed cut-off and empty AI output being returned as a finished answer (audit P0-2). `POST /api/cases/{id}/ai/assist` now returns `truncated` (true when the provider stopped at its length limit) and answers 502 for an empty reply, which is still audited. `ESM_AI_MAX_TOKENS` sets the length (default 500, unchanged). The temperature is still fixed at 0.2. Tested against a loopback stand-in, not a live provider. The web UI display of `truncated` is separate work.

Fixed outbound delivery tests that could not fail for the reason they gave (audit P1-23, service tests). Added a test that a webhook is delivered with a verifiable signature, using the new `jobs::deliver_with`, and that the production worker sends nothing to a listening loopback receiver. The connector and federation refusal tests now allow plain HTTP, so only the address check can satisfy them. The closed-port webhook assertion is removed. The UI mock API part of the finding is not addressed here. Delivery to a real external receiver was not tried.

Fixed the tests for the Microsoft Graph mail worker and AI assist running a copy of the code (audit P1-22). `mail_worker::sync_with_reqwest` and `routes::ai::assist_case_with_reqwest` are removed; the tests now call `mail_worker::sync` and `routes::ai::assist`, which production calls, with a client allowed to reach a loopback stand-in. The HTTP handler's own client setup is still only exercised up to its refusal of loopback. No live Graph or AI provider was used.

The deployment kits, identity guide and README also cover settings that come with the other audit fixes: `ESM_OIDC_USER_CLAIM` (passed by the compose kit and the Helm chart; in the Entra ID guide, with the SCIM mapping of `objectId` to `externalId` in place of Entra's default `mailNickname`), `ESM_SIGNED_REQUESTS_PER_MINUTE`, `ESM_AI_MAX_TOKENS`, and the need for `ESM_SECRET_KEY` in production. The service reads and enforces these only with those fixes merged.

Fixed (audit P2-11): CI builds both images and starts them and the deployment kits (`make test-deploy`, on an Ubuntu 26.04 runner for its Podman 5), checks the build with Rust 1.99, the oldest the crates claim, and runs `scripts/test-docs`. The Makefile passes `--locked` to Cargo. Not tested: the workflow has never run on GitHub; its steps were run locally on macOS.

Fixed (audit P2-12): the README describes every setting the service reads, in one table. Beyond the Slack pair the audit named, the Microsoft Graph mail worker's, ClamAV's and others were in no operator document. `scripts/test-docs` fails when the source names an `ESM_` setting the README does not. Not tested: that each description is complete, or settings read by libraries under names the source does not spell out.

Fixed (audit P1-24): documents now say what the code does. The DPIA template says attachment files are stored and what the subject access export does and does not cover, and records the third-party AI risk. `RECOVERY.md` says to back up `ESM_SECRET_KEY`, without which a restored database cannot open its secrets. Spec 7.2 names all three routes that take a signature instead of a token, spec 9 lists every path (case merge and links, configuration export and import, AI, attachments, analytics and more), and spec 14 no longer states a number of Rust tests. `scripts/test-docs`, part of `make test`, checks the paths and the key. Not tested: the wording itself, and a restore with a lost or changed key.

Fixed (audit P1-3): the Entra ID guide (`deploy/identity/entra-id-oidc-scim.md`) now describes settings that work. Its role map had the wrong shape and gave no tenant, it set `ESM_OIDC_AUDIENCE`, `ESM_OIDC_ROLE_CLAIM` and `ESM_OIDC_TENANT`, which nothing reads, and it left out that Entra access tokens carry no `email_verified`, that the API registration needs version 2 tokens, and that the web UI must ask for the API's scope. `scripts/test-deploy entra` checks the guide's names and role map against the service. Not tested: a live Entra ID tenant, its token contents (taken from Microsoft's documentation), or SCIM provisioning.

Fixed (audit P1-2): the deployment kits give the web UI settings it reads: `ESM_API_URL` (port 1241), `OIDC_*` and `PUBLIC_OIDC_DIRECT_ENABLED`, not `ESM_API_BASE_URL` and `ESM_OIDC_*`, which it ignored in favour of `http://localhost:1241`. They also set `ADDRESS_HEADER=x-forwarded-for` and `XFF_DEPTH=1` for the TLS proxy in front, which the web UI needs once it forwards the browser's address for the service's admin IP allow-list; that change to the UI is not part of this one. The UI image now runs as user `1000:1000`, because Kubernetes could not tell that `node` is not root, and the Helm chart runs one UI replica, since sessions live in its memory. `scripts/test-deploy kits` signs in through each kit's web UI with a stand-in identity provider. Not tested: a real provider, a real reverse proxy, `ADDRESS_HEADER` against a UI that reads it, or a Kubernetes cluster.

Fixed (audit P1-1): the three deployment kits can start the service. They set `DB_URL` (not `DATABASE_URL`) with TLS, listen on 1241, use the `ESM_OIDC_AUDIENCES` and `ESM_OIDC_ROLES_CLAIM` names, leave the OpenID Connect settings unset without an issuer, build the service from the repository root, and mount the PostgreSQL 19 volume at `/var/lib/postgresql`. Two further faults stopped them: the kits logged in as `esm_app`, which the migrations create without a login, and nothing ran the migrations. The Podman kits now start PostgreSQL with a certificate you make, run `db migrate` with the owner and the service as `esm_runtime`; all kits carry `ESM_SECRET_KEY` and `TRUSTED_PROXIES`. Operators must follow the new steps in each kit's README. `scripts/test-deploy kits` starts all three on Podman with a stand-in identity provider. Not tested: systemd, a Kubernetes cluster, a real identity provider, a reverse proxy, or moving a database made by the earlier kit files.

Fixed (audit P2-1): Podman builds OCI images by default and drops the image's `HEALTHCHECK`. `compose.yaml`, the Podman compose kit and the Quadlet service unit now declare their own, and `make images` builds with `--format docker`. `scripts/test-deploy compose` checks that the service in `compose.yaml` becomes healthy. Not tested: health-triggered restarts.

Fixed (audit P0-1): the service image installs `ca-certificates`. Without them it did not start with `ESM_PASETO_KEYS_URL` or `ESM_OIDC_ISSUER` ("could not build HTTP client"), and could make no outbound HTTPS request. `scripts/test-deploy image` starts the built image both ways. Not tested: a request to a real identity provider or webhook receiver over HTTPS.

- Upgraded to `axa` 0.31 and `axa-test` 0.22. Rust 1.101.0 toolchain, minimum supported Rust 1.99.
- **Operators:** check the unique indexes on `axa_queue` before deploying over an existing database; see axa's
  `help/upgrading-to-0.31`.

Upgraded the SvelteKit UI to `@lilydesignsystem/themes@0.18.1`, `@lilydesignsystem/svelte-headless@0.27.2`, and `@lilydesignsystem/svelte-data-grid@0.13.2`, removed duplicated `:root[data-text-size="..."]` rules in `src/app.css` (built into all `0.18.1` themes), mapped `--esm-link`, `--esm-danger`, and `--esm-border-strong` onto Lily's `--lily-link`, `--lily-error-text`, and `--lily-border-strong` tokens, scoped bare `a` colour rules to exclude `.button` and `.skip-link`, added Lily's headless `SkipLink` to `+layout.svelte`, aligned `ErrorNotice.svelte` with Lily's `ErrorSummary` / `.error-notice` composition, and updated `spec/extraction-candidates.md`. Browser tests used stand-ins; adopting Lily's `SortableTable` preset and standalone `preferences.css` awaits the next `@lilydesignsystem/*` npm releases (both are already in `lily-design-system` `main`).

Upgraded the Rust service to `axa 0.33.0` and `axa-test 0.24.0`, deleting `src/oidc.rs` (770 lines) and adopting `axa::oidc` (`OidcSettings`, `OidcVerifier`), `axa::paseto::Guard::with_verifier` multi-verifier dispatch, `axa::paseto::key_fetch` (`KeySetSource`, `load_verifier`, `spawn_key_refresh`, adding `ESM_PASETO_KEYS_FILE` support), `axa::postgres_sqlx::begin_with_role`, and `axa::environment::secret_from_env`.

Added test-to-production declarative tenant configuration promotion (`GET /api/config/export`, `POST /api/config/import` with `dry_run` rollback preview and idempotent apply for languages, departments, workflows, catalogue items, SLA/default SLA/OLA policies, runbooks, and guided flows — strictly excluding cases, PII, and signing/API secrets). Tested cross-tenant UAT-to-prod promotion; admin UI screen remains optional future polish.

Added atomic same-department duplicate case merge (`POST /api/cases/{id}/merge`) linking `duplicate_of`, recording cross-reference comments, closing the source case, enforcing deterministic lock ordering and `cases::load()` visibility, and auditing `case.merged`. UI button on `/cases/[id]` remains optional future polish.

Added the `/admin/ai` administration screen to configure opt-in local semantic duplicate-ticket detection (`GET`/`PUT /api/settings/semantic`) and tenant-owned AI/LLM policy, restricted-case gate, tool allow-lists, and daily caps (`GET`/`PUT /api/ai/policy`). Browser tests used stand-ins.

Added the collapsible Attachments panel (`GET`/`POST /api/cases/{id}/attachments`, download & delete) and the Opt-In AI Assist & Guardrailed Actions approval panel (`POST /api/cases/{id}/ai/assist`, `GET`/`POST /api/cases/{id}/ai/actions`, approve/reject) to `/cases/[id]`. Browser tests used stand-ins.

Added opt-in tenant-owned AI/LLM policy, OpenAI-compatible adapter, and guardrailed human-in-the-loop agentic actions (`GET`/`PUT /api/ai/policy`, `POST /api/cases/{id}/ai/assist`, `GET`/`POST /api/cases/{id}/ai/actions`, `POST /api/cases/{id}/ai/actions/{action_id}/decide`, OQ-3). Off by default; excludes restricted-department cases unless `allow_restricted` is explicitly opted in; never sends internal staff notes; seals API keys with AES-256-GCM (covered by `POST /api/compliance/rotate-secrets`); enforces SSRF protection, tool allow-lists, daily caps, human approval gates, and ids-only audit logging. Apply migration `20261230000021_ai_policy_and_actions.sql` before rollout. Tested against a local mock OpenAI-compatible server; live external LLM providers and an admin AI policy UI screen remain untested/unbuilt.

Added built-in opt-in Microsoft Graph mail polling and reply worker (`src/mail_worker.rs`, off unless `ESM_GRAPH_TENANT`, `ESM_GRAPH_MAILBOX`, `ESM_GRAPH_CATALOGUE_KEY`, and `ESM_GRAPH_TOKEN`/`ESM_GRAPH_TOKEN_FILE` are set; wired into `jobs::spawn` with SSRF-safe HTTP client), reusing `domain::email` parsing, bilingual thank-you detection, erasure guards, and `FOR UPDATE SKIP LOCKED` reply delivery. Tested against an in-process mock Microsoft Graph HTTP server; live Microsoft 365 mailbox and IMAP/SMTP polling remain unverified.

Added opt-in local semantic duplicate-ticket detection (`GET`/`PUT /api/settings/semantic`, default off, `domain::semantic` 128-dim L2-normalized feature-hashed word + trigram vectors stored on `cases.semantic_vector`, returned as `semantic_duplicates` on `POST /api/cases/triage` under forced RLS with zero external API calls and restricted-department exclusion). Apply migration `20261230000020_semantic_dedup.sql` before rollout. Dedicated `pgvector` HNSW indexing for very large tenants (>100k cases) remains optional future tuning.

Added staff document upload extraction (`POST /api/documents/extract/upload` supporting UTF-8 `.txt`/`.csv`, pure-Rust PDF literal text-stream extraction via `domain::extract::extract_pdf_text`, and optional SSRF-safe `ESM_OCR_URL` sidecar fallback for scanned PDFs/images, discarding uploaded bytes immediately) and a file-upload form on `/documents`. Live external OCR sidecars remain untested; browser tests used stand-ins.

Added tenant-isolated case and knowledge article attachments (`GET`/`POST /api/cases/{id}/attachments`, `GET`/`POST /api/knowledge/{id}/attachments`, `GET`/`DELETE /api/attachments/{id}`) with fail-closed MIME allow-list, magic-byte verification, built-in EICAR rejection, optional ClamAV `INSTREAM` TCP scanning (`ESM_CLAMAV_ADDR`), safe download headers (`Content-Disposition: attachment`, `X-Content-Type-Options: nosniff`), automatic cascade deletion on case erasure, DSAR metadata export, and BFF header relay. Apply migration `20261230000019_attachments.sql` before rollout. ClamAV scanning was tested against an in-process mock TCP responder; live ClamAV daemon and attachment upload UI on `/cases/[id]` remain unbuilt/untested.

Added the `/admin/flows` visual guided troubleshooting flow editor (`GET`/`POST /api/flows`, `DELETE /api/flows/{id}`) allowing department staff and administrators to author, edit, publish, and delete acyclic decision-tree flows. Browser tests used stand-ins.

Added paired bilingual fields (`secondary_name`, `secondary_description`, `translation_stale`) on service catalogue items (`POST`/`GET /api/catalogue`), bilingual full-text indexing in `GET /api/search` and `POST /api/cases/triage`, and side-by-side secondary-language inputs and stale badges in `/admin/catalogue`. Apply migration `20261230000018_bilingual_catalogue.sql` before rollout. Browser tests used stand-ins.

Added background SSRF-safe HTTP delivery worker for outbound cross-entity federation brokering (`jobs::deliver_federation_events`, `federation_outbox` under forced RLS with `FOR UPDATE SKIP LOCKED`, exponential backoff, fresh per-attempt HMAC-SHA256 `X-ESM-Federation-Signature` signing, remote case-number acknowledgement updates, and ids-only `federation.delivered` / `federation.delivery_failed` audit events). Apply migration `20261230000017_federation_delivery.sql` before rollout. Tested against a local loopback receiver and SSRF refusal; live multi-instance peer delivery remains unverified.

Added the conversational intake handoff widget on the `/` self-service portal (`POST /api/channels/chat/handoff` with idempotency key and a narrow BFF proxy exception keeping external channel webhooks blocked) so employees can escalate an assistant exchange directly into a `chat`-channel case carrying the full transcript. Browser tests used stand-ins.

Added zero-downtime secret key rotation (`ESM_SECRET_KEY_PREVIOUS` / `ESM_SECRET_KEY_PREVIOUS_FILE` fallback on `secrets::open`, `secrets::rotate_in_tx`, and admin `POST /api/compliance/rotate-secrets`) re-encrypting stored `webhooks`, `federation_peers`, and `connectors` signing secrets under forced RLS with counts-only audit logging. Optional field-level encryption for arbitrary case fields remains unbuilt.

Added background SSRF-safe HTTP delivery worker for queued external connector runs (`jobs::deliver_connector_runs`, using `FOR UPDATE SKIP LOCKED`, exponential backoff, HMAC-SHA256 `X-ESM-Signature` / `Idempotency-Key` headers, and ids-only `connector.run_succeeded` / `connector.run_failed` audit events). Apply migration `20261230000016_connector_run_delivery.sql` before rollout. Tested against a local loopback receiver and SSRF refusal; live external HRIS/ERP/iPaaS delivery remains unverified.

Added the `/changes` Change Calendar & Freeze-Window management screen (`GET /api/changes/calendar`, `POST`/`DELETE /api/change-freezes`) linked from the top navigation menu for staff and administrators. Browser tests used stand-ins.

Added `/admin/runbooks` operational runbook authoring UI (`GET`/`POST`/`DELETE /api/runbooks`) and `/admin/connectors` external system-of-record connector management UI (`GET`/`POST`/`DELETE /api/connectors`, with one-time signing secret display). Browser tests used stand-ins.

Added the tenant fallback default SLA editor on `/admin/sla` (`GET`/`PUT /api/sla-policies/defaults`) and the `/admin/status` service-status advisory publishing screen (`GET`/`POST`/`DELETE /api/status-notices`). Browser tests used stand-ins.

Added operational runbook apply (`POST /api/cases/{id}/runbooks/{key}/apply`), colleague `@mention` quick-insert picker, point-of-resolution `"Draft KB article from resolution"` button (`POST /api/cases/{id}/draft-article`), Post-Incident Review initiation (`POST /api/cases/{id}/pir`), and Change Schedule & conflict warning panel (`PUT /api/cases/{id}/schedule`) to `/cases/[id]`. Browser tests used stand-ins.

Added the local triage & similar-cases panel (`POST /api/cases/triage`), linked Known Error workaround banner, and Problem KEDB workaround/bulk-broadcast panel on `/cases/[id]`. Browser tests used stand-ins.

Added opt-in Post-Incident Review (PIR) initiation (`POST /api/cases/{id}/pir`) for resolved or closed major incidents, spawning a linked PIR/problem case (`caused_by`) and/or attaching a reusable PIR checklist runbook in one audited transaction. One-click PIR button on `/cases/[id]` is not built yet.

Added opt-in public service-status / outage advisories (`GET`/`POST /api/status-notices`, `DELETE /api/status-notices/{id}` under forced RLS) and displayed active advisories as an accessible banner on the `/` self-service portal (explicitly authored advisories only; never auto-exposes internal or restricted case subjects). Apply migration `20261230000015_status_notices.sql` before rollout. Admin publishing UI screen is not built yet; browser tests used stand-ins.

Added Change Calendar scheduling (`PUT /api/cases/{id}/schedule` with `change_type` `standard`/`normal`/`emergency` and `planned_start`/`planned_end`), tenant change-freeze/blackout windows (`GET`/`POST /api/change-freezes`, `DELETE /api/change-freezes/{id}` under forced RLS), concurrent shared-asset and freeze conflict detection, and `GET /api/changes/calendar`. Apply migration `20261230000014_change_calendar.sql` before rollout. Visual change calendar UI is not built yet.

Added Known Error Database (KEDB) support on `problem` cases (`PUT /api/cases/{id}/workaround` storing `known_error` and `workaround`, surfaced automatically as `linked_known_errors` on visible linked cases without leaking restricted problems) and extended `POST /api/cases/{id}/broadcast` so resolving a problem can broadcast and bulk-resolve linked own-department incidents. Apply migration `20261230000013_known_error_database.sql` before rollout. KEDB UI panel on `/cases/[id]` is not built yet.

Added point-of-resolution knowledge capture (`POST /api/cases/{id}/draft-article`) so owning-department agents can generate an unpublished draft KB article from a resolved or closed case's latest public resolution note (strictly excluding internal notes and requiring review before publishing). One-click button in the `/cases/[id]` UI is not built yet.

Added permission-safe `@username` mention notifications inside agent case comments (`case.mentioned` inbox entry, enforced by `inbox_for` department audience rules so unpermitted users never learn a restricted case exists, with UI label in `notificationText`). Autocomplete `@` picker UI in the comment box is not built yet.

Added deterministic bilingual (`en`, `cy`, `fr`) thank-you detection in `domain/src/email.rs` and `cases::mail_case` so brief gratitude replies on resolved email threads append a comment without reopening the case or clearing `resolved_at`, while substantive follow-ups reopen the case to `in_progress`. No live mail gateway tested.

Added optional CIDR IP allow-list (`ESM_ADMIN_IP_ALLOWLIST`, pure Rust IPv4/IPv6 CIDR matcher, fail-closed on malformed config) restricting `/scim/*`, `/api/audit*`, `/api/compliance/*`, `/api/federation/peers*`, `/api/connectors*`, `/api/webhooks*`, `/api/assets/sync`, and `/api/channels/email*` while keeping 2FA/password policies in the enterprise IdP. Tested via unit and router integration tests; not yet tested behind a live corporate load balancer.

Added caller-scoped Model Context Protocol (MCP) JSON-RPC 2.0 endpoint (`POST /api/mcp`) supporting `initialize`, `ping`, `tools/list`, and `tools/call` (`get_blueprint`, `search_esm`, `list_cases`, `get_case`, `suggest_triage`, `create_case`) strictly behind bearer-token auth, forced RLS, `cases::load()`, rate limits, and audit logging. Live integration with external MCP desktop clients (Claude/Copilot/Codex) is not tested yet.

Added external system-of-record connector registry and idempotent signed run log (`GET`/`POST /api/connectors`, `DELETE /api/connectors/{id}`, `GET /api/cases/{id}/connectors/runs`, `POST /api/cases/{id}/connectors/{key}/run`, OQ-4) under forced RLS with encrypted signing secrets (`ESM_SECRET_KEY`), department allow-lists, restricted-case confirmation, and ids-only audit logging. Apply migration `20261230000012_external_connectors.sql` before rollout. Background HTTP delivery worker and admin UI screen for connectors are not built yet.

Added an accessible `Table` | `Board` Kanban status view toggle on `/cases` with inline agent triage controls and added narrow-screen (`375×812`) Playwright usability and axe WCAG 2.2 AA tests. Tested in Chromium with stand-ins; browsers other than Chromium remain unverified.

Added asset `maintenance_mode` flag, asset register filters (`GET /api/assets?kind=&site=&maintenance=`, with UI filter bar and maintenance checkbox on `/admin/assets`), and idempotent inbound MDM/RMM asset inventory sync (`POST /api/assets/sync`, admin or `svc` machine peer, preserving asset UUIDs and existing case attachments). Apply migration `20261230000011_asset_maintenance_mode.sql` before rollout. Live Intune/Jamf/Fleet connector testing is not done yet; browser tests used stand-ins.

Added reusable agent operational runbooks (`GET`/`POST /api/runbooks`, `DELETE /api/runbooks/{id}`, `POST /api/cases/{id}/runbooks/{key}/apply`) under forced RLS so agents can attach audited checklist and approval steps to active incidents and changes. Apply migration `20261230000010_agent_runbooks.sql` before rollout. Runbook authoring UI is not built yet.

Added local-first triage and similar-case suggestions (`POST /api/cases/triage`) powered by PostgreSQL `tsvector` under forced RLS, suggesting matching catalogue items, KB articles, and similar visible cases with their latest public resolution note while strictly excluding restricted cases outside caller membership and all internal notes (zero external LLM calls). UI widget on `/cases/[id]` is not built yet.

Added tenant-level fallback default SLA policies (`GET`/`PUT /api/sla-policies/defaults`, applied automatically when a case's department+priority has no explicit SLA policy) and the ids-only `case.satisfaction.low` webhook event when a requester rates a case `<= 2` (never exposing the numeric score in webhooks or audit logs). Apply migration `20261230000009_default_sla_policies.sql` before rollout. Admin UI editor for default fallback SLAs is not built yet.

Added UI controls for asset-to-asset dependencies on `/admin/assets` (`GET`/`POST`/`DELETE /api/assets/{id}/dependencies`) and audit-chain tail anchor checkpoints (`GET /api/audit/anchor`) plus audited DSAR export (`GET /api/compliance/dsar/{subject}`) on `/audit`. Browser tests used stand-ins.

Added `/admin/federation` peer management UI (list, register with one-time signing secret display, delete) and the collapsible `"Cross-entity federation"` brokering panel on `/cases/[id]` (`co_own`, `warm_transfer`, `child`, with restricted-case confirmation). Automatic background HTTP push remains unbuilt; browser tests used stand-ins.

Added the `/admin/schedules` management screen for recurring service requests and one-off expiry triggers (list, create, manual `"Run due schedules now"`, and delete). Browser tests used stand-ins.

Added workflow builder UI fields for N-of-M approval quorum (`approvers` pool and `quorum` count) on `/admin/workflows` and quorum vote progress display on `/cases/[id]`. Browser tests used stand-ins.

Extracted the shared SvelteKit BFF layer (OIDC PKCE/JWKS verification, single-flight session refresh, parameterised cookie policy, auth-service client with `X-CSRF-Token`, proxy guard, security headers, SvelteKit route/hook factories, and container HTTP entry point) into `axa-sveltekit-bff@0.1.0` (`https://github.com/publicprojects-io/axa-sveltekit-bff`, published on npm) and rewired the ESM UI to consume it from npm. Browser tests used stand-ins; live OIDC provider testing, container image build verification, and independent sign-on security review remain open.

Added sovereign deployment kits — rootless Podman systemd Quadlet bundle (`deploy/quadlet/`) and Kubernetes Helm chart (`deploy/helm/esm/`) — zero-config enterprise identity & mail gateway packs (`deploy/identity/` for Entra ID OIDC+SCIM, Keycloak realm template, and centralised mail gateway relay), and the `sqlx` offline query-checking evaluation (`docs/sqlx-query-checking-evaluation.md`). None of these deployment templates or identity packs have been tested on a live Kubernetes cluster, systemd host, Entra ID tenant, or live mail relay, and no container images are published yet.

Added optional AES-256-GCM at-rest encryption for webhook and federation signing secrets (`ESM_SECRET_KEY` / `ESM_SECRET_KEY_FILE`, tenant-bound AAD, `enc:v1:` envelope with transparent read of legacy plaintext rows). Optional field-level encryption for arbitrary case fields and automatic key-rotation re-encryption are not built yet.

Added Microsoft Teams outgoing webhook intake (`POST /api/channels/teams/command`, HMAC-SHA256 verified, returning Adaptive Card JSON for `create`, `status` and suggestions) and idempotent conversational intake handoff (`POST /api/channels/chat/handoff`, opening a case under channel `chat` with the full transcript). Live Microsoft Teams tenant delivery and a dedicated real-time chat widget UI are not built yet.

Added N-of-M quorum approval policies (`approvers` pool and `quorum` count on `approval` workflow steps, backed by forced-RLS `task_votes`) alongside existing chained conditional approvals (`depends_on` + `when`). Enforces distinct eligible voters (with approval cover support), refuses double-voting and self-approval, and immediately rejects on any veto. Apply migration `20261230000008_quorum_approvals.sql` before rollout. Workflow builder UI fields for `quorum`/`approvers` are not built yet.

Added guided troubleshooting decision-tree self-service flows (`GET`/`POST /api/flows`, `DELETE /api/flows/{id}` with acyclic tree validation under forced RLS) and an interactive guided troubleshooting runner on `/knowledge` that walks employees to a self-service fix or opens a pre-filled `/request/[key]` with the troubleshooting trail. Apply migration `20261230000007_guided_flows.sql` before rollout. Visual flow authoring UI is not built yet; browser tests used stand-ins.

Added signed cross-entity federation brokering (`GET`/`POST /api/federation/peers`, `DELETE /api/federation/peers/{id}`, `GET /api/cases/{id}/federation`, `POST /api/cases/{id}/federate`, and signed `POST /api/federation/inbound`) with `co_own`, `warm_transfer` (pauses local SLA clock), and `child` modes, strict forced PostgreSQL RLS, exclusion of internal notes, and explicit confirmation for restricted cases. Apply migration `20261230000006_federation_brokering.sql` before rollout. Automatic background HTTP push to remote instances and a federation admin UI screen are not built yet.

Case updates that change nothing return 422 and leave the first response and targets alone. Concurrent edits from two browsers were not tested.

Navigating to another case clears drafts. The case list restores filters with browser history. Tested with stand-ins in Chromium only.

SLA deadlines keep partial minutes and long waits, including after a priority change. Previous waits still have only whole-minute precision. No production upgrade was tested.

Added paging to knowledge, assets and ready tasks. The audit log keeps its sequence cursor. No snapshot across pages or load testing.

Waiting pauses outstanding task deadlines, including steps released during the wait. No task deadline notifications or real-time updates.

SLA working calendars accept public holidays as local dates. No automatic holiday imports or testing with a live calendar service.

Added raw mail intake, duplicate and automated message handling, requester threads, and opt-in agent
replies through the original gateway. Only uniquely provisioned senders can use raw mail. The parsed
endpoint remains available. No SMTP client, attachments or live mail gateway testing.

Requesters and agents have an in-app inbox and personal unread counts. Case updates, public comments,
assignments, ready tasks and SLA alerts link back to cases. No push or automatic email delivery, historical
backfill or load testing.

Workflow authors can name an approver. Agents can schedule, replace and revoke cover in their
departments. No substitute chains or directory lookup. Browser tests use a stand-in service.

Added opt-in case retention by department, legal holds and confirmed case erasure. The audit
chain keeps actor ids. No subject-wide erasure, backup deletion or live gateway testing. Browser
tests use stand-ins.

Published the OpenAPI 3.1 document in the repository and at authenticated GET /api/openapi.json.
Tests compare it with the service route table. No generated SDKs or exhaustive payload validation.

Added shared limits for authenticated reads and writes, with Retry-After, and 24-hour idempotency
keys for case submissions, parsed mail, updates, comments and task decisions. Browser retries
reuse keys while the page stays open. No anonymous traffic limits, administrative write replay
or production load testing.

Added PostgreSQL logical backup and restore commands, a two-tenant drill and a
[high-availability guide](RECOVERY.md). Tested synthetic data on one local cluster and
an empty schema across two clusters. No built-in encryption, scheduling, automatic
failover or production recovery test.

Administrators in the owning department can remove outgoing links and detach assets
from a case. Legal holds protect both. Repeating an addition leaves the audit log unchanged.
Asset and webhook editing remain open. Browser tests used stand-ins.

Administrators can edit assets in the register (`PUT /api/assets/{id}`), including changing
tags while keeping asset ids and existing case attachments. Retiring assets is not built.
Browser tests used stand-ins.

Administrators can edit webhook URLs and subscribed events (`PUT /api/webhooks/{id}`). The
signing secret stays unchanged and is not shown again; undelivered events for unsubscribed
kinds are dropped. Browser tests used stand-ins and live webhook delivery was not tested.

Administrators can retire and reactivate assets (`PUT /api/assets/{id}` with `retired`, and
`GET /api/assets?all=true`). Retired assets cannot be attached to new cases while existing
attachments remain. Apply migration `20261229000004_asset_retirement.sql` before rollout.
Browser tests used stand-ins and a production upgrade was not tested.

Staff can list active provisioned users (`GET /api/users`, user names and display names only)
and the case assignment field suggests them by name while still accepting any subject id.
Browser tests used stand-ins.

Administrators can delete unused catalogue items (`DELETE /api/catalogue/{key}`). Restricted
departments also require department membership so outside administrators cannot probe whether
cases exist. Items referenced by cases return 422. Browser tests used stand-ins.

Owning agents and administrators (on unrestricted cases) can inspect case visibility rules
(`GET /api/cases/{id}/access` and "Who can see this case" on the case page), including active
approval cover. Restricted inspections are audited. Browser tests used stand-ins.

Staff can list visible cases attached to an asset (`GET /api/assets/{id}/cases` and the Cases
action on `/admin/assets`), using the same visibility and restricted-subject rules as the case
list. Browser tests used stand-ins.

Requesters can submit a one-time 1–5 satisfaction rating on resolved or closed cases
(`POST /api/cases/{id}/satisfaction`). Individual scores are never audited or exposed;
department averages in `/api/analytics/summary` and `/insight` are suppressed below 5 responses.
Apply migration `20261229000005_case_satisfaction.sql` before rollout. Browser tests used
stand-ins and a production upgrade was not tested.

Department staff and administrators can edit, unpublish and republish knowledge articles
(`PUT /api/knowledge/{id}` and `GET /api/knowledge?all=true`). Unpublished articles are hidden
from self-service suggestions. Browser tests used stand-ins.

Restyled the case workspace with Lily headless components (`BreadcrumbNav`, `ToolBar`, `Badge`,
`StatusTag`, `StepList` chevron progress bar, section jump bar, and `Avatar` activity cards)
inspired by HaloITSM while keeping ESM's top navigation bar and no sidebar. Tested with
stand-ins and axe WCAG 2.2 AA in light and dark modes in Chromium only.

Added `kind` filtering on `GET /api/cases` and quick queue filter pills (`All`, `My Work`,
`Incidents`, `Requests`, `Problems`, `Changes`) on `/cases`. Browser tests used stand-ins.

Added a role-filtered `Cmd+K` / `Ctrl+K` command palette using Lily's `Command` component
for instant navigation across pages and case queues. Browser tests used stand-ins.

Added inline case triage on `/cases` (quick Take, priority and status controls for
owning-department staff) alongside an Assignee column. Browser tests used stand-ins.

Added department-owned agent macros / canned responses (`GET`/`POST /api/macros`,
`PUT`/`DELETE /api/macros/{id}`, `/admin/macros` and macro picker on `/cases/[id]`) and
atomic one-click resolve with a public `resolution_note` via `PATCH /api/cases/{id}`. Apply
migration `20261229000006_agent_macros.sql` before rollout. Browser tests used stand-ins and
a production upgrade was not tested.

Added major incident mode (`major_incident` on incident cases via `PATCH /api/cases/{id}`)
and broadcast updates (`POST /api/cases/{id}/broadcast`) that propagate a public comment
and optional resolution to linked non-terminal child cases owned by the caller's departments.
Apply migration `20261229000007_major_incident.sql` before rollout. Browser tests used stand-ins
and a production upgrade was not tested.

Added built-in department starter packs (`GET /api/starter-packs`,
`POST /api/starter-packs/{key}/apply` and installer on `/admin`) covering IT Service Desk,
HR Starter/Mover/Leaver (cross-department onboarding & offboarding), Facilities & Estates,
Finance & Procurement, and Legal/FOI (20-working-day statutory SLA calendar). Browser tests
used stand-ins.

Added operational safety & hazard risk scoring (`PUT /api/cases/{id}/hazard` with likelihood ×
severity 1–5 scoring, risk bands `low`/`moderate`/`high`/`critical`, a resolution-note gate for
critical scores ≥ 16, and UI assessment controls on change and incident cases). Apply migration
`20261229000008_safety_hazard.sql` before rollout. Browser tests used stand-ins and a production
upgrade was not tested.

Added knowledge article helpfulness feedback (`POST /api/knowledge/{id}/feedback`), optional
`review_due_at` dates, and a staff-only stale-article review queue (`GET /api/knowledge?stale=true`
and `Review due` filter on `/knowledge`). Apply migration
`20261229000009_knowledge_feedback_review.sql` before rollout. Browser tests used stand-ins
and a production upgrade was not tested.

Extended the asset register with optional facilities & field-equipment fields (`site`,
`building`, `maintenance_window`, `access_clearance`) on `POST`/`PUT /api/assets`,
`/admin/assets`, and attached-asset displays on `/cases/[id]`. Apply migration
`20261229000010_asset_facilities.sql` before rollout. Browser tests used stand-ins and a
production upgrade was not tested.

Added time-series volume/SLA trend analytics (`GET /api/analytics/trends`), cross-department
task handoff latency reporting, and audited CSV/JSON summary exports
(`GET /api/analytics/export?format=csv|json`) with restricted-department and small-group
satisfaction suppression, surfaced on `/insight`. Browser tests used stand-ins.

Added PostgreSQL `tsvector` GIN full-text search (`GET /api/search?q=...`) across active
catalogue items, published knowledge articles, and visible cases under forced tenant RLS
(excluding task-only restricted cases from subject matching to prevent keyword oracle leaks).
Apply migration `20261229000011_full_text_search.sql` before rollout. Production upgrade was
not tested.

Added statutory multilingual parity support: tenant official language pair configuration
(`GET`/`PUT /api/languages`), paired secondary-language fields and automatic
`translation_stale` detection on knowledge articles, `language` tagging on cases, and
small-group-suppressed (`k >= 5`) language-parity analytics (`GET /api/analytics/language-parity`).
Apply migration `20261229000012_multilingual_parity.sql` before rollout. UI editors for
secondary-language fields and production upgrade were not built/tested yet.

Added privacy-safe agent collision presence (`GET`/`POST /api/cases/{id}/presence`), a
Server-Sent Events stream (`GET /api/cases/{id}/events`, emitting only opaque actor/activity
pairs after `load()` visibility checks — never restricted case content), and live peer
collision notices on `/cases/[id]`. Apply migration `20261230000005_case_presence.sql` before
rollout. Live multi-browser SSE streaming was not tested; browser tests used stand-ins.

Extended Slack slash commands (`POST /api/channels/slack/command`) with `create <catalogue_key> <subject>`
and requester-scoped `status <number>` commands, and wired the portal assistant's suggested
catalogue links to pre-fill subject and description on `/request/[key]`. Live Slack workspace
delivery was not tested; browser tests used stand-ins.

Added scheduled recurring service requests and one-off contract/licence/right-to-work expiry
triggers (`GET`/`POST /api/schedules`, `DELETE /api/schedules/{id}`, `POST /api/schedules/run`,
and background `FOR UPDATE SKIP LOCKED` sweep in `jobs::spawn`). Apply migration
`20261230000004_scheduled_requests.sql` before rollout. Admin UI screen for schedules is not
built yet and production upgrade was not tested.

Added external audit-chain hash anchoring checkpoint (`GET /api/audit/anchor`) and audited
subject-access export (`GET /api/compliance/dsar/{subject}`), strictly omitting restricted
departments outside the caller's membership and internal staff notes. Automated off-host WORM
shipping is left to operators.

Added split-pane bilingual knowledge article editing with translation-stale badges on
`/knowledge`, live form preview pane in `/admin/catalogue`, and the language-parity compliance
table on `/insight`. Browser tests used stand-ins.

Added Active Offer language-skill routing and extended SCIM 2.0 directory metadata
(`preferredLanguage`, `languages`, `department`, `location`, `manager` on `users`): requests
without an explicit language inherit the requester's `preferredLanguage`, and secondary-language
cases automatically route to the least-loaded active department agent with that language skill.
Apply migration `20261230000003_user_directory_languages.sql` before rollout. Live Entra ID /
LDAP sync was not tested.

Added lightweight acyclic asset-to-asset dependency relationships
(`GET`/`POST /api/assets/{id}/dependencies`, `DELETE /api/assets/{id}/dependencies/{target}`)
for multi-asset upstream/downstream impact analysis. Apply migration
`20261230000002_asset_dependencies.sql` before rollout. Production upgrade was not tested.

Added Operational Level Agreements (`GET`/`PUT /api/ola-policies`, `tasks.ola_due_at`,
OLA tracking in `/api/analytics/trends` handoffs, and OLA controls on `/admin/sla`) to track
internal task-department handoff targets alongside employee-facing SLAs. Apply migration
`20261230000001_ola_policies.sql` before rollout. Browser tests used stand-ins and a production
upgrade was not tested.

Added sub-case / child-request spawning (`POST /api/cases/{id}/subcases` and `"Spawn sub-case"`
on `/cases/[id]`) so owning agents can launch independent multi-team child cases with their own
department, workflow and SLA targets, automatically linked via `caused_by`. Browser tests used
stand-ins.

Added in-repo procurement & assurance documentation (`docs/assurance/dpia-template.md`,
`docs/assurance/iso27001-cyber-essentials.md`, `docs/assurance/api-security.md`),
collaborative public-good governance guide (`docs/governance.md`), and a sovereign
Podman Compose deployment kit (`deploy/podman/compose.sovereign.yaml`, `deploy/podman/README.md`).
The sovereign compose stack has not yet been tested end-to-end against a live reverse proxy or
real Entra ID tenant.

## 0.1.0 - 2026-12-28

First version: service catalogue with conditional forms, cases, workflows and approvals, SLA escalation, lexical
self-service, Slack and email intake, document field extraction, webhooks, SCIM users, hash-chained audit, analytics,
row-level multi-tenancy.

Sign-on as in Project Portfolio Management: emailed magic link, optional federated SSO, optional direct OpenID
Connect; the service accepts the authentication service's tokens and a provider's.

The case page sets the assignee and priority, links cases and attaches assets by tag (links now show case numbers;
neither links nor assets can be removed). A finished case keeps its priority, and an empty change is refused (it used
to count as the first response). Administrators register assets on a new screen; a duplicate tag is now refused (it
was a server error), and so is a duplicate department key.
Administrators see inactive catalogue items and can reactivate them.
Administrators add and remove webhooks on a new screen; removal is a new API call.
SLA targets pause while a case is waiting. The case list is read in pages.

Not done or not verified: see [spec §14](spec/14-implementation-status.md). No load, failover or restore testing; no
real Slack, Entra ID or mail gateway; no independent security review.
