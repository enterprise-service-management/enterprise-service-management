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
  let problem = $state<string | null>(null);
  let saved = $state("");
  let busy = $state(false);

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
    problem = null;
    saved = "";
  }

  function reset() {
    editing = null;
    title = body = "";
    published = true;
    problem = null;
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    saved = "";
    const trimmedTitle = title.trim();
    try {
      if (editing) {
        await api(`/knowledge/${editing}`, {
          method: "PUT",
          body: {
            title: trimmedTitle,
            body: body.trim(),
            department,
            published,
          },
        });
        saved = `Article "${trimmedTitle}" saved.`;
      } else {
        await api("/knowledge", {
          method: "POST",
          body: { title: trimmedTitle, body: body.trim(), department },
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
{#each data.articles.rows as article (article.id)}
  <details class="card">
    <summary>
      {article.title} ({nameOf(article.department_id)}){article.published ===
      false
        ? " — unpublished"
        : ""}
    </summary>
    <pre>{article.body}</pre>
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
