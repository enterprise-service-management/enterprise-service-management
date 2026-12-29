<script lang="ts">
  import Pages from "#lib/components/Pages.svelte";
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import type { Article } from "#lib/api/types.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  let editing = $state<string | null>(null);
  let title = $state("");
  let body = $state("");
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
    department =
      data.departments.find((d) => d.id === article.department_id)?.key ?? "";
    published = article.published !== false;
    reviewDueAt = article.review_due_at ?? "";
    problem = null;
    saved = "";
  }

  function reset() {
    editing = null;
    title = body = "";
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
        : ""}{isStale(article) ? " — review due" : ""}
    </summary>
    <pre>{article.body}</pre>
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
    <label class="field">Title <input required bind:value={title} /></label>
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
      Text <textarea rows="8" required bind:value={body}></textarea>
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
