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
      </tr>
    </thead>
    <tbody>
      {#each data.departments as d (d.key)}
        <tr>
          <th scope="row">{d.name}</th><td>{d.key}</td><td>
            {d.restricted ? "Yes" : "No"}
          </td>
        </tr>
      {:else}
        <tr><td colspan="3">No departments yet.</td></tr>
      {/each}
    </tbody>
  </table>
</div>

<h2>Add a department</h2>
<ErrorNotice message={problem} />
<p role="status">{saved}</p>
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
