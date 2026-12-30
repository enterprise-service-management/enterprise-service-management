<script lang="ts">
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import { dateTime, words } from "#lib/format.js";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  let title = $state("");
  let severity = $state<"info" | "maintenance" | "degraded" | "outage">(
    "maintenance",
  );
  let body = $state("");
  let busy = $state(false);
  let problem = $state<string | null>(null);
  let saved = $state("");

  async function publish(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    saved = "";
    try {
      await api("/status-notices", {
        method: "POST",
        body: {
          title: title.trim(),
          severity,
          body: body.trim(),
        },
      });
      saved = `Published advisory "${title.trim()}".`;
      title = "";
      body = "";
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function remove(id: string, label: string) {
    busy = true;
    problem = null;
    saved = "";
    try {
      await api(`/status-notices/${id}`, { method: "DELETE" });
      saved = `Removed advisory "${label}".`;
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }
</script>

<h1>Service status advisories</h1>
<p>
  Explicitly authored advisories shown at the top of the self-service portal.
  Internal or restricted case details are never published automatically.
</p>
<ErrorNotice message={problem} />
{#if saved}<p role="status">{saved}</p>{/if}

<div class="table-scroll">
  <table>
    <caption>Published service status advisories</caption>
    <thead>
      <tr>
        <th scope="col">Title</th>
        <th scope="col">Severity</th>
        <th scope="col">Details</th>
        <th scope="col">Published</th>
        <th scope="col">Action</th>
      </tr>
    </thead>
    <tbody>
      {#each data.notices as notice (notice.id)}
        <tr>
          <th scope="row">{notice.title}</th>
          <td>{words(notice.severity)}</td>
          <td>{notice.body}</td>
          <td>{dateTime(notice.created_at)}</td>
          <td>
            <button
              type="button"
              class="button"
              disabled={busy}
              aria-label="Remove advisory {notice.title}"
              onclick={() => remove(notice.id, notice.title)}
            >
              Remove
            </button>
          </td>
        </tr>
      {:else}
        <tr><td colspan="5">No service status advisories published.</td></tr>
      {/each}
    </tbody>
  </table>
</div>

<h2>Publish an advisory</h2>
<form onsubmit={publish} class="stack">
  <label class="field">
    Advisory title
    <input required maxlength="200" bind:value={title} />
  </label>
  <label class="field">
    Severity
    <select bind:value={severity}>
      <option value="info">Info</option>
      <option value="maintenance">Maintenance</option>
      <option value="degraded">Degraded</option>
      <option value="outage">Outage</option>
    </select>
  </label>
  <label class="field">
    Advisory message
    <textarea rows="3" required maxlength="2000" bind:value={body}></textarea>
  </label>
  <div>
    <button type="submit" class="button primary" disabled={busy}>
      Publish advisory
    </button>
  </div>
</form>
