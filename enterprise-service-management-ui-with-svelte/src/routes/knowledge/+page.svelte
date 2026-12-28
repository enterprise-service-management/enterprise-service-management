<script lang="ts">
  import Pages from "#lib/components/Pages.svelte";
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  let title = $state("");
  let body = $state("");
  let department = $state("");
  let problem = $state<string | null>(null);
  let saved = $state("");

  const writable = $derived(
    data.departments.filter(
      (d) => data.me?.admin || data.me?.departments.includes(d.key),
    ),
  );
  const nameOf = (id: string | null) =>
    data.departments.find((d) => d.id === id)?.name ?? "General";

  async function add(event: SubmitEvent) {
    event.preventDefault();
    problem = null;
    saved = "";
    try {
      await api("/knowledge", {
        method: "POST",
        body: { title, body, department },
      });
      saved = `Article "${title}" added.`;
      title = body = "";
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    }
  }
</script>

<h1>Knowledge</h1>
{#each data.articles.rows as article (article.id)}
  <details class="card">
    <summary>{article.title} ({nameOf(article.department_id)})</summary>
    <pre>{article.body}</pre>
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
  <h2>Add an article</h2>
  <ErrorNotice message={problem} />
  <p role="status">{saved}</p>
  <form onsubmit={add} class="stack">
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
    <div><button type="submit" class="button primary">Add article</button></div>
  </form>
{/if}
