<script lang="ts">
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  let key = $state("");
  let name = $state("");
  let restricted = $state(false);
  let problem = $state<string | null>(null);
  let saved = $state("");

  const managed = $derived(
    data.departments.filter((d) => data.me?.departments.includes(d.key)),
  );
  let selected = $state("");
  const target = $derived(
    managed.find((d) => d.key === selected) ?? managed[0],
  );
  let days = $derived<number | undefined>(target?.retention_days ?? 0);
  let busy = $state(false);

  async function retention(event: SubmitEvent) {
    event.preventDefault();
    if (!target || days === undefined) return;
    const question =
      days === 0
        ? `Disable automatic erasure for ${target.name}?`
        : `Permanently erase eligible cases in ${target.name} after ${days} days? Existing cases may be erased on the next sweep.`;
    if (!confirm(question)) return;
    busy = true;
    problem = null;
    saved = "";
    try {
      await api("/retention", {
        method: "PUT",
        body: { department: target.key, retention_days: days },
      });
      saved = "Retention policy saved.";
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function installPack(packKey: string, packName: string) {
    busy = true;
    problem = null;
    saved = "";
    try {
      const res = await api<{
        departments_created: number;
        workflows_created: number;
        catalogue_created: number;
      }>(`/starter-packs/${encodeURIComponent(packKey)}/apply`, {
        method: "POST",
        body: {},
      });
      saved = `Installed ${packName}: ${res.departments_created} department(s), ${res.workflows_created} workflow(s), ${res.catalogue_created} catalogue item(s) added.`;
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function add(event: SubmitEvent) {
    event.preventDefault();
    problem = null;
    saved = "";
    try {
      await api("/departments", {
        method: "POST",
        body: { key: key.trim(), name: name.trim(), restricted },
      });
      saved = `Department "${name}" added.`;
      key = name = "";
      restricted = false;
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    }
  }
</script>

<h1>Departments</h1>
<div class="table-scroll">
  <table>
    <caption>Departments</caption>
    <thead>
      <tr>
        <th scope="col">Name</th><th scope="col">Key</th><th scope="col">
          Restricted
        </th>
        <th scope="col">Automatic erasure</th>
      </tr>
    </thead>
    <tbody>
      {#each data.departments as d (d.key)}
        <tr>
          <th scope="row">{d.name}</th><td>{d.key}</td><td>
            {d.restricted ? "Yes" : "No"}
          </td>
          <td>{d.retention_days ? `After ${d.retention_days} days` : "Off"}</td>
        </tr>
      {:else}
        <tr><td colspan="4">No departments yet.</td></tr>
      {/each}
    </tbody>
  </table>
</div>

<ErrorNotice message={problem} />
<p role="status">{saved}</p>
{#if target}
  <h2>Case retention</h2>
  <p>
    Automatically erase closed, cancelled and rejected cases after this many
    full days from the final status or latest comment, whichever came later.
    Holds and pending replies block erasure. Audit entries remain.
  </p>
  <form class="row" onsubmit={retention}>
    <label class="field">
      Retention department
      <select
        value={target.key}
        onchange={(event) => (selected = event.currentTarget.value)}
        disabled={busy}
      >
        {#each managed as d (d.key)}<option value={d.key}>
            {d.name}
          </option>{/each}
      </select>
    </label>
    <label class="field">
      Retention days (0 turns off erasure)
      <input
        type="number"
        required
        min="0"
        max="36500"
        bind:value={days}
        disabled={busy}
      />
    </label>
    <button
      type="submit"
      class="button"
      disabled={busy || days === (target.retention_days ?? 0)}
    >
      Save retention
    </button>
  </form>
{/if}

<h2>Add a department</h2>
<form onsubmit={add} class="stack">
  <label class="field">Key <input required bind:value={key} /></label>
  <label class="field">Name <input required bind:value={name} /></label>
  <label>
    <input type="checkbox" bind:checked={restricted} />
    Restricted: its cases are hidden from administrators outside it
  </label>
  <div>
    <button type="submit" class="button primary">Add department</button>
  </div>
</form>

<h2>Starter packs</h2>
<p>
  Install ready-to-run department templates (departments, workflows, catalogue
  forms and default business-hour SLAs). Existing items are kept unchanged.
</p>
<div class="stack">
  {#each data.packs as pack (pack.key)}
    <article class="card stack">
      <div class="row">
        <strong>{pack.name}</strong>
        <span class="muted">
          {pack.department}{pack.restricted ? " (restricted)" : ""} ·
          {pack.catalogue_keys.length} items · {pack.workflow_keys.length}
          {pack.workflow_keys.length === 1 ? "workflow" : "workflows"}
        </span>
      </div>
      <p>{pack.description}</p>
      <div>
        <button
          type="button"
          class="button"
          disabled={busy}
          onclick={() => installPack(pack.key, pack.name)}
        >
          Install {pack.name}
        </button>
      </div>
    </article>
  {/each}
</div>
