<script lang="ts">
  import { goto, invalidateAll } from "$app/navigation";
  import { api, messageOf, submissionKeys } from "#lib/api/client.js";
  import type {
    CaseAccess,
    Priority,
    Relation,
    Status,
    Task,
  } from "#lib/api/types.js";
  import {
    assignmentChange,
    canComment,
    canRequestErasure,
    canReprioritise,
    linkView,
    RELATIONS,
    statusChoices,
    taskDecisions,
  } from "#lib/case-view.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import { dateTime, words } from "#lib/format.js";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  const found = $derived(data.found);
  const me = $derived(data.me);
  const choices = $derived(me ? statusChoices(found, me) : []);
  const fields = $derived(Object.entries(found.form_data ?? {}));

  let next = $state("");
  // Start from the case, and follow it again after each save or navigation.
  let assignee = $derived(found.assignee ?? "");
  let priority = $derived(found.priority);
  const change = $derived(assignmentChange(found, assignee, priority));
  const priorities: Priority[] = ["low", "normal", "high", "urgent"];
  const others = $derived(data.others.filter((c) => c.id !== found.id));
  const relations = Object.entries(RELATIONS) as [Relation, string][];
  let relation = $state<Relation>("relates_to");
  let other = $state("");
  let tag = $state("");
  let body = $state("");
  let internal = $state(false);
  let emailReply = $state(false);
  let emailQueued = $state(false);
  let notes = $state<Record<string, string>>({});
  let problem = $state<string | null>(null);
  let busy = $state(false);

  const canInspectAccess = $derived(
    found.can_work || Boolean(me?.admin && !found.restricted),
  );
  let accessReport = $state<CaseAccess | null>(null);
  let accessLoading = $state(false);
  let accessProblem = $state<string | null>(null);

  async function loadAccess(event: Event) {
    const details = event.currentTarget as HTMLDetailsElement;
    if (!details.open || accessReport || accessLoading) return;
    accessLoading = true;
    accessProblem = null;
    try {
      accessReport = await api<CaseAccess>(`/cases/${found.id}/access`);
    } catch (e) {
      accessProblem = messageOf(e);
    } finally {
      accessLoading = false;
    }
  }

  const keys = submissionKeys();

  async function send(
    path: string,
    method: string,
    payload?: unknown,
  ): Promise<boolean> {
    busy = true;
    problem = null;
    try {
      const url = `/cases/${found.id}${path}`;
      const keyed =
        method === "PATCH" ||
        path === "/comments" ||
        path.startsWith("/tasks/");
      await api(url, {
        method,
        body: payload,
        ...(keyed ? { idempotencyKey: keys.forBody(url, payload) } : {}),
      });
      await invalidateAll();
      keys.finish(url);
      return true;
    } catch (e) {
      problem = messageOf(e);
      return false;
    } finally {
      busy = false;
    }
  }

  let confirmation = $state("");
  let rating = $state("5");
  let ratedNow = $state(false);

  async function submitRating(event: SubmitEvent) {
    event.preventDefault();
    if (await send("/satisfaction", "POST", { rating: Number(rating) })) {
      ratedNow = true;
    }
  }

  async function setHold(held: boolean) {
    if (
      !held &&
      !confirm(
        `Release the hold on case ${found.number}? Scheduled erasure may run immediately.`,
      )
    )
      return;
    confirmation = "";
    await send("/legal-hold", "PUT", { legal_hold: held });
  }

  async function erase(event: SubmitEvent) {
    event.preventDefault();
    if (!canRequestErasure(found) || confirmation !== String(found.number))
      return;
    busy = true;
    problem = null;
    try {
      await api(`/cases/${found.id}/erase`, {
        method: "POST",
        body: { number: found.number },
      });
      await goto("/cases", { replaceState: true, invalidateAll: true });
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function changeStatus(event: SubmitEvent) {
    event.preventDefault();
    if (next && (await send("", "PATCH", { status: next as Status })))
      next = "";
  }

  async function assign(event: SubmitEvent) {
    event.preventDefault();
    if (change) await send("", "PATCH", change);
  }

  async function link(event: SubmitEvent) {
    event.preventDefault();
    if (await send("/links", "POST", { to: other, relation })) other = "";
  }

  async function attach(event: SubmitEvent) {
    event.preventDefault();
    if (await send("/assets", "POST", { tag: tag.trim() })) tag = "";
  }

  const canRemove = $derived(
    me?.admin && found.can_work && found.legal_hold === false,
  );

  async function remove(path: string | null, question: string) {
    if (path && canRemove && !busy && confirm(question))
      await send(path, "DELETE");
  }

  async function comment(event: SubmitEvent) {
    event.preventDefault();
    emailQueued = false;
    const notify = found.can_email && !internal && emailReply;
    if (
      await send("/comments", "POST", {
        body,
        internal: found.can_work && internal,
        ...(notify ? { email_reply: true } : {}),
      })
    ) {
      emailQueued = !!notify;
      body = "";
      internal = false;
      emailReply = false;
    }
  }

  const decide = (task: Task, decision: string) =>
    send(`/tasks/${encodeURIComponent(task.key)}`, "POST", {
      decision,
      note: notes[task.key] ?? "",
    });

  const decisionWords = {
    done: "Mark done",
    approve: "Approve",
    reject: "Reject",
  };
</script>

<h1>Case {found.number}: {found.subject}</h1>
<ErrorNotice message={problem} />

{#if found.restricted && !found.can_work && found.requester === undefined}
  <p class="card">
    This is a restricted case. You can see only the tasks of your department,
    not its details or comments.
  </p>
{/if}

<dl>
  <dt>Status</dt>
  <dd>{words(found.status)}</dd>
  <dt>Priority</dt>
  <dd>{words(found.priority)}</dd>
  <dt>Department</dt>
  <dd>{found.department}{found.restricted ? " (restricted)" : ""}</dd>
  {#if found.catalogue_name}<dt>Request type</dt>
    <dd>{found.catalogue_name}</dd>{/if}
  {#if found.requester}<dt>Requester</dt>
    <dd>{found.requester}</dd>{/if}
  {#if found.assignee}<dt>Assignee</dt>
    <dd>{found.assignee}</dd>{/if}
  {#if found.queue}<dt>Queue</dt>
    <dd>{found.queue}</dd>{/if}
  {#if found.channel}<dt>Received by</dt>
    <dd>{found.channel}</dd>{/if}
  {#if found.created_at}<dt>Raised</dt>
    <dd>{dateTime(found.created_at)}</dd>{/if}
  {#if found.response_due}<dt>Respond by</dt>
    <dd>{dateTime(found.response_due)}</dd>{/if}
  {#if found.resolve_due}<dt>Resolve by</dt>
    <dd>{dateTime(found.resolve_due)}</dd>{/if}
</dl>

{#if found.status === "waiting" && found.resolve_due}
  <p>
    The clock stops while the case waits. The times above move on when work
    resumes.
  </p>
{/if}

{#if canInspectAccess}
  <details class="card" ontoggle={loadAccess}>
    <summary>Who can see this case</summary>
    {#if accessLoading}
      <p>Checking access rules…</p>
    {:else if accessProblem}
      <ErrorNotice message={accessProblem} />
    {:else if accessReport}
      <ul>
        <li>
          Owning department <strong>{accessReport.department}</strong>: full
          access and may work the case.
        </li>
        <li>
          Requester <strong>{accessReport.requester}</strong>: everything except
          internal notes.
        </li>
        <li>
          Administrators outside {accessReport.department}: {accessReport.administrators_see
            ? "read-only access."
            : "no access (restricted department)."}
        </li>
        {#each accessReport.task_departments as entry (entry.department)}
          <li>
            Task department <strong>{entry.department}</strong>: {entry.scope ===
            "tasks_only"
              ? "heading and own tasks only (restricted)."
              : "read-only access."}
          </li>
        {/each}
        {#each accessReport.active_approval_cover as cover (`${cover.department}-${cover.approver}-${cover.deputy}`)}
          <li>
            Active approval cover: <strong>{cover.deputy}</strong> covers
            <strong>{cover.approver}</strong> in {cover.department} until
            {dateTime(cover.ends_at)}.
          </li>
        {/each}
      </ul>
    {/if}
  </details>
{/if}

{#if found.description}
  <h2>Details</h2>
  <pre>{found.description}</pre>
{/if}
{#if fields.length > 0}
  <h2>Form answers</h2>
  <dl>
    {#each fields as [key, value] (key)}
      <dt>{words(key)}</dt>
      <dd>
        {typeof value === "boolean" ? (value ? "Yes" : "No") : String(value)}
      </dd>
    {/each}
  </dl>
{/if}

{#if choices.length > 0}
  <h2>Change status</h2>
  <form onsubmit={changeStatus} class="row">
    <label class="field">
      New status
      <select bind:value={next} required>
        <option value="">Choose one</option>
        {#each choices as status (status)}<option value={status}>
            {words(status)}
          </option>{/each}
      </select>
    </label>
    <button type="submit" class="button" disabled={busy}>Change status</button>
  </form>
{/if}

{#if me && found.requester === me.sub && (found.status === "resolved" || found.status === "closed")}
  <h2>Satisfaction</h2>
  {#if found.satisfaction_rated || ratedNow}
    <p role="status">Thank you for rating this case.</p>
  {:else}
    <form onsubmit={submitRating} class="row">
      <label class="field">
        How satisfied were you with the outcome?
        <select bind:value={rating}>
          <option value="5">5 — Very satisfied</option>
          <option value="4">4 — Satisfied</option>
          <option value="3">3 — Neutral</option>
          <option value="2">2 — Dissatisfied</option>
          <option value="1">1 — Very dissatisfied</option>
        </select>
      </label>
      <button type="submit" class="button" disabled={busy}>
        Submit rating
      </button>
    </form>
  {/if}
{/if}

{#if found.can_work}
  <h2>Assignment</h2>
  <form onsubmit={assign} class="row">
    <label class="field">
      Assignee (user id; empty for nobody)
      <input bind:value={assignee} list="assignee-users" maxlength="200" />
    </label>
    <datalist id="assignee-users">
      {#each data.users as user (user.user_name)}
        <option value={user.user_name}>
          {user.display_name || user.user_name}
        </option>
      {/each}
    </datalist>
    {#if me && assignee !== me.sub}
      <button type="button" class="button" onclick={() => (assignee = me.sub)}>
        Assign to me
      </button>
    {/if}
    {#if canReprioritise(found.status)}
      <label class="field">
        Priority
        <select bind:value={priority}>
          {#each priorities as level (level)}
            <option value={level}>{words(level)}</option>
          {/each}
        </select>
      </label>
    {/if}
    <button type="submit" class="button" disabled={busy || !change}>
      Save assignment
    </button>
  </form>
{/if}

{#if me?.admin && found.can_work && found.legal_hold !== undefined}
  <h2>Case retention</h2>
  {#if found.legal_hold}
    <p role="status">
      A legal hold protects this case, its links and its attached assets from
      removal.
    </p>
    <button
      class="button"
      type="button"
      disabled={busy}
      onclick={() => setHold(false)}
    >
      Release legal hold
    </button>
  {:else}
    <button
      class="button"
      type="button"
      disabled={busy}
      onclick={() => setHold(true)}
    >
      Place legal hold
    </button>
    {#if canRequestErasure(found)}
      <details>
        <summary>Erase this case</summary>
        <p>
          This permanently removes the request, tasks, comments, mail, links and
          notifications. The audit log remains. A linked hold or pending email
          blocks erasure.
        </p>
        <form class="row" onsubmit={erase}>
          <label class="field">
            Type {found.number} to confirm erasure
            <input
              required
              autocomplete="off"
              inputmode="numeric"
              bind:value={confirmation}
            />
          </label>
          <button
            type="submit"
            class="button"
            disabled={busy || confirmation !== String(found.number)}
          >
            Permanently erase case {found.number}
          </button>
        </form>
      </details>
    {/if}
  {/if}
{/if}

<h2>Tasks</h2>
{#each found.tasks as task (task.key)}
  <section class="card" aria-labelledby="task-{task.key}">
    <h3 id="task-{task.key}">{task.title}</h3>
    <p>
      {task.kind === "approval" ? "Approval" : "Work"} by {task.department}.
      State: {words(task.state)}.
      {#if task.paused}Deadline paused.{:else if task.due_at}Due {dateTime(
          task.due_at,
        )}.{/if}
      {#if task.approver}
        Named approver is {task.approver}.
        {#if task.can_decide && task.approver !== me?.sub}You can decide on
          their behalf.{/if}
      {/if}
      {#if task.completed_by}Completed by {task.completed_by}.{/if}
    </p>
    {#if task.note}<pre>{task.note}</pre>{/if}
    {#if me}
      {const decisions = $derived(taskDecisions(task, found.requester, me))}
      {#if decisions.length > 0}
        <div class="row">
          <label class="field">
            Note for {task.title} (optional)
            <input bind:value={notes[task.key]} />
          </label>
          {#each decisions as decision (decision)}
            <button
              type="button"
              class="button"
              disabled={busy}
              onclick={() => decide(task, decision)}
            >
              {decisionWords[decision]}: {task.title}
            </button>
          {/each}
        </div>
      {/if}
    {/if}
  </section>
{:else}
  <p>This case has no tasks.</p>
{/each}

{#if found.assets.length > 0 || found.can_work}
  <h2>Assets</h2>
  <ul>
    {#each found.assets as asset (asset.id)}<li>
        {asset.tag}: {asset.name} ({asset.kind})
        {#if canRemove}
          <button
            type="button"
            class="button"
            disabled={busy}
            aria-label={`Detach ${asset.tag}`}
            onclick={() =>
              remove(
                `/assets/${asset.id}`,
                `Detach ${asset.tag} from case ${found.number}? It will remain in the asset register.`,
              )}
          >
            Detach
          </button>
        {/if}
      </li>{:else}<li>No assets attached.</li>{/each}
  </ul>
{/if}
{#if found.can_work}
  <form onsubmit={attach} class="row">
    <label class="field">
      Asset tag
      <input bind:value={tag} list="asset-tags" required />
    </label>
    <datalist id="asset-tags">
      {#each data.assets as asset (asset.id)}
        <option value={asset.tag}>{asset.name}</option>
      {/each}
    </datalist>
    <button type="submit" class="button" disabled={busy}>Attach asset</button>
  </form>
{/if}

{#if found.links.length > 0 || found.can_work}
  <h2>Linked cases</h2>
  <ul>
    {#each found.links as entry (`${entry.from_case}-${entry.to_case}-${entry.relation}`)}
      {const view = $derived(linkView(entry, found.id))}
      <li>
        {view.before}
        <a href="/cases/{view.other}">{view.label}</a>
        {view.after}
        {#if canRemove && view.removePath}
          <button
            type="button"
            class="button"
            disabled={busy}
            aria-label={`Remove link to ${view.label} (${RELATIONS[entry.relation]})`}
            onclick={() =>
              remove(
                view.removePath,
                `Remove the link “Case ${found.number} ${RELATIONS[entry.relation]} ${view.label}”? Both cases will remain.`,
              )}
          >
            Remove link
          </button>
        {/if}
      </li>
    {:else}
      <li>No linked cases.</li>
    {/each}
  </ul>
{/if}
{#if found.can_work && others.length > 0}
  <form onsubmit={link} class="row">
    <label class="field">
      This case
      <select bind:value={relation}>
        {#each relations as [value, text] (value)}
          <option {value}>{text}</option>
        {/each}
      </select>
    </label>
    <label class="field">
      Other case
      <select bind:value={other} required>
        <option value="">Choose one</option>
        {#each others as c (c.id)}
          <option value={c.id}>{c.number}: {c.subject}</option>
        {/each}
      </select>
    </label>
    <button type="submit" class="button" disabled={busy}>Link case</button>
  </form>
{/if}

{#if me && canComment(found, me)}
  <h2>Comments</h2>
  {#each found.comments as entry (entry.id)}
    <article class="card">
      <p>
        <strong>{entry.author}</strong>, {dateTime(entry.created_at)}
        {#if entry.internal}<em>(internal note)</em>{/if}
      </p>
      <pre>{entry.body}</pre>
    </article>
  {:else}
    <p>No comments yet.</p>
  {/each}
  {#if emailQueued}
    <p role="status">Comment added and email queued for delivery.</p>
  {/if}
  <form onsubmit={comment} class="stack">
    <label for="comment">Add a comment</label>
    <textarea id="comment" rows="3" required bind:value={body}></textarea>
    {#if found.can_work}
      <label>
        <input
          type="checkbox"
          bind:checked={internal}
          onchange={() => (emailReply = false)}
        />
        Internal note, hidden from the requester
      </label>
      {#if found.can_email}
        <label>
          <input
            type="checkbox"
            bind:checked={emailReply}
            disabled={internal}
          />
          Email this comment to the requester
        </label>
      {/if}
    {/if}
    <div>
      <button type="submit" class="button primary" disabled={busy}>
        {emailReply && !internal
          ? "Add comment and queue email"
          : "Add comment"}
      </button>
    </div>
  </form>
{:else if found.comments.length > 0}
  <h2>Comments</h2>
  {#each found.comments as entry (entry.id)}
    <article class="card">
      <p>
        <strong>{entry.author}</strong>{entry.internal
          ? " (internal note)"
          : ""}
      </p>
      <pre>{entry.body}</pre>
    </article>
  {/each}
{/if}
