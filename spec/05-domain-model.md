## 5. Domain model

5.1 A tenant has departments, workflows, catalogue items, cases, assets, knowledge articles, users and webhooks.

5.2 A catalogue item has a `kind` (request, incident, problem, change), form fields (text, textarea, number, date,
boolean, select, email; each optionally asked only `when` conditions hold), routing rules and an optional workflow key.

5.3 A case has a number unique in its tenant, a queue, a priority, a status, a channel (portal, email, chat, slack,
api), targets and, from a workflow, tasks. Its form data, description and requester never change after it is made.

5.4 Statuses: new → in_progress ⇄ waiting → resolved → closed; new, in_progress and waiting may be cancelled; a refused
approval rejects. A resolved case may be reopened. A case with open tasks cannot be resolved by hand.

5.5 Task states: pending → ready → done or rejected; skipped when its condition is false, or the case is refused or
cancelled. A task becomes ready when every dependency is done or skipped.
