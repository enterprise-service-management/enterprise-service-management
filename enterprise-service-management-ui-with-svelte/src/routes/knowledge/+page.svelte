<script lang="ts">
  import Pages from "#lib/components/Pages.svelte";
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import type { Article, GuidedFlow } from "#lib/api/types.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  let activeFlowId = $state<string | null>(null);
  let trail = $state<{ nodeId: string; choice?: string }[]>([]);

  const activeFlow = $derived(
    data.flows.find((f: GuidedFlow) => f.id === activeFlowId) ?? null,
  );
  const currentNode = $derived.by(() => {
    const last = trail.at(-1);
    if (!activeFlow || !last) return null;
    return activeFlow.nodes.find((n) => n.id === last.nodeId) ?? null;
  });

  function startFlow(flow: GuidedFlow) {
    activeFlowId = flow.id;
    trail = [{ nodeId: flow.start_node }];
  }

  function chooseOption(label: string, next: string) {
    const last = trail.at(-1);
    if (!last) return;
    trail = [
      ...trail.slice(0, -1),
      { nodeId: last.nodeId, choice: label },
      { nodeId: next },
    ];
  }

  function stepBack() {
    if (trail.length <= 1) return;
    const prev = trail.at(-2);
    if (!prev) return;
    trail = [...trail.slice(0, -2), { nodeId: prev.nodeId }];
  }

  function closeFlow() {
    activeFlowId = null;
    trail = [];
  }

  function prefillHref(flow: GuidedFlow, catalogueKey: string): string {
    const summary = trail
      .map((step) => {
        const node = flow.nodes.find((n) => n.id === step.nodeId);
        return step.choice
          ? `${node?.prompt ?? step.nodeId} -> ${step.choice}`
          : (node?.prompt ?? step.nodeId);
      })
      .join("\n");
    const params = new URLSearchParams({
      subject: flow.title,
      description: `Guided troubleshooting steps:\n${summary}`,
    });
    return `/request/${catalogueKey}?${params.toString()}`;
  }

  let editing = $state<string | null>(null);
  let title = $state("");
  let body = $state("");
  let secondaryTitle = $state("");
  let secondaryBody = $state("");
  let department = $state("");
  let published = $state(true);
  let reviewDueAt = $state("");
  let feedbackNotice = $state("");
  let problem = $state<string | null>(null);
  let saved = $state("");
  let busy = $state(false);
  const today = new Date().toISOString().slice(0, 10);
  const isStale = (a: Article) =>
    Boolean(a.review_due_at && a.review_due_at <= today);

  async function vote(article: Article, helpful: boolean) {
    busy = true;
    problem = null;
    feedbackNotice = "";
    try {
      await api(`/knowledge/${article.id}/feedback`, {
        method: "POST",
        body: { helpful },
      });
      feedbackNotice = `Feedback recorded for "${article.title}".`;
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  const writable = $derived(
    data.departments.filter(
      (d) => data.me?.admin || data.me?.departments.includes(d.key),
    ),
  );
  const nameOf = (id: string | null) =>
    data.departments.find((d) => d.id === id)?.name ?? "General";
  const canEdit = (article: Article) =>
    Boolean(
      data.me?.admin || writable.some((d) => d.id === article.department_id),
    );

  function edit(article: Article) {
    editing = article.id;
    title = article.title;
    body = article.body;
    secondaryTitle = article.secondary_title ?? "";
    secondaryBody = article.secondary_body ?? "";
    department =
      data.departments.find((d) => d.id === article.department_id)?.key ?? "";
    published = article.published !== false;
    reviewDueAt = article.review_due_at ?? "";
    problem = null;
    saved = "";
  }

  function reset() {
    editing = null;
    title = body = secondaryTitle = secondaryBody = "";
    published = true;
    reviewDueAt = "";
    problem = null;
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    saved = "";
    const trimmedTitle = title.trim();
    const review_due_at = reviewDueAt.trim() || null;
    // Left out means "keep" to the service, so an edit says null to clear a
    // field. A new article has nothing to clear.
    const translation = {
      secondary_title: secondaryTitle.trim() || null,
      secondary_body: secondaryBody.trim() || null,
    };
    const secondary = Object.fromEntries(
      Object.entries(translation).filter(([, value]) => value !== null),
    );
    try {
      if (editing) {
        await api(`/knowledge/${editing}`, {
          method: "PUT",
          body: {
            title: trimmedTitle,
            body: body.trim(),
            department,
            published,
            review_due_at,
            ...translation,
          },
        });
        saved = `Article "${trimmedTitle}" saved.`;
      } else {
        await api("/knowledge", {
          method: "POST",
          body: {
            title: trimmedTitle,
            body: body.trim(),
            department,
            review_due_at,
            ...secondary,
          },
        });
        saved = `Article "${trimmedTitle}" added.`;
      }
      reset();
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }
</script>

<h1>Knowledge</h1>
{#if data.flows.length > 0}
  <section class="card stack" aria-label="Guided troubleshooting">
    <h2>Guided troubleshooting</h2>
    {#if activeFlow && currentNode}
      <p class="muted">
        {activeFlow.title} ({activeFlow.department_name})
      </p>
      <p><strong>{currentNode.prompt}</strong></p>
      {#if currentNode.options && currentNode.options.length > 0}
        <div class="row">
          {#each currentNode.options as opt (opt.next + opt.label)}
            <button
              type="button"
              class="button"
              onclick={() => chooseOption(opt.label, opt.next)}
            >
              {opt.label}
            </button>
          {/each}
        </div>
      {:else}
        {#if currentNode.resolution}
          <p>{currentNode.resolution}</p>
        {/if}
        {#if currentNode.catalogue_key || activeFlow.fallback_catalogue_key}
          <p>
            <a
              class="button"
              href={prefillHref(
                activeFlow,
                currentNode.catalogue_key ??
                  activeFlow.fallback_catalogue_key ??
                  "",
              )}
            >
              Open pre-filled request
            </a>
          </p>
        {/if}
      {/if}
      <div class="row">
        {#if trail.length > 1}
          <button type="button" class="button" onclick={stepBack}>Back</button>
        {/if}
        <button type="button" class="button" onclick={closeFlow}>
          Close guide
        </button>
      </div>
    {:else}
      <div class="row">
        {#each data.flows as flow (flow.id)}
          <button type="button" class="button" onclick={() => startFlow(flow)}>
            Start: {flow.title}
          </button>
        {/each}
      </div>
    {/if}
  </section>
{/if}
{#if data.isStaff}
  <nav aria-label="Knowledge views" class="action-bar">
    <a
      class={["pill-action", !data.stale && "pill-active"]}
      aria-current={!data.stale ? "page" : undefined}
      href="/knowledge"
    >
      All articles
    </a>
    <a
      class={["pill-action", data.stale && "pill-active"]}
      aria-current={data.stale ? "page" : undefined}
      href="/knowledge?stale=true"
    >
      Review due
    </a>
  </nav>
{/if}
{#if feedbackNotice}<p role="status">{feedbackNotice}</p>{/if}
{#each data.articles.rows as article (article.id)}
  <details class="card">
    <summary>
      {article.title} ({nameOf(article.department_id)}){article.published ===
      false
        ? " — unpublished"
        : ""}{isStale(article) ? " — review due" : ""}{article.translation_stale
        ? " — translation stale"
        : ""}
    </summary>
    <pre>{article.body}</pre>
    {#if article.secondary_title || article.secondary_body}
      <div class="card stack">
        <strong>
          {data.languages.secondary_language ?? "Secondary"}: {article.secondary_title ??
            ""}
        </strong>
        {#if article.secondary_body}<pre>{article.secondary_body}</pre>{/if}
      </div>
    {/if}
    {#if article.review_due_at}
      <p class="muted">Review due: {article.review_due_at}</p>
    {/if}
    <div class="row">
      {#if article.published !== false}
        <span>Did this article help?</span>
        <button
          type="button"
          class="button"
          disabled={busy}
          aria-label="Yes, {article.title} helped"
          onclick={() => vote(article, true)}
        >
          Yes ({article.helpful_yes ?? 0})
        </button>
        <button
          type="button"
          class="button"
          disabled={busy}
          aria-label="No, {article.title} did not help"
          onclick={() => vote(article, false)}
        >
          No ({article.helpful_no ?? 0})
        </button>
      {/if}
      {#if canEdit(article)}
        <button
          type="button"
          class="button"
          disabled={busy}
          aria-label="Edit {article.title}"
          onclick={() => edit(article)}
        >
          Edit
        </button>
      {/if}
    </div>
  </details>
{:else}
  <p>No articles yet.</p>
{/each}
<Pages
  name="articles"
  path="/knowledge"
  page={data.articles.page}
  more={data.articles.more}
/>

{#if writable.length > 0}
  <h2>{editing ? "Edit article" : "Add an article"}</h2>
  <ErrorNotice message={problem} />
  <p role="status">{saved}</p>
  <form onsubmit={save} class="stack">
    <div class="split-pane">
      <div class="stack">
        <h3>Primary ({data.languages.primary_language})</h3>
        <label class="field">Title <input required bind:value={title} /></label>
        <label class="field">
          Text <textarea rows="8" required bind:value={body}></textarea>
        </label>
      </div>
      <div class="stack">
        <h3>
          Secondary ({data.languages.secondary_language ?? "optional"})
        </h3>
        <label class="field">
          Secondary title (optional)
          <input bind:value={secondaryTitle} />
        </label>
        <label class="field">
          Secondary text (optional)
          <textarea rows="8" bind:value={secondaryBody}></textarea>
        </label>
      </div>
    </div>
    <label class="field">
      Department
      <select required bind:value={department}>
        <option value="">Choose one</option>
        {#each writable as d (d.key)}<option value={d.key}>
            {d.name}
          </option>{/each}
      </select>
    </label>
    <label class="field">
      Review due date (optional)
      <input type="date" bind:value={reviewDueAt} />
    </label>
    {#if editing}
      <label>
        <input type="checkbox" bind:checked={published} /> Published (visible to everyone
        and self-service)
      </label>
    {/if}
    <div class="row">
      <button type="submit" class="button primary" disabled={busy}>
        {editing ? "Save article" : "Add article"}
      </button>
      {#if editing}
        <button type="button" class="button" disabled={busy} onclick={reset}>
          Cancel
        </button>
      {/if}
    </div>
  </form>
{/if}
