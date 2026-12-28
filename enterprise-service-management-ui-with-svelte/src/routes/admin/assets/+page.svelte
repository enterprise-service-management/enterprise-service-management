<script lang="ts">
  import Pages from "#lib/components/Pages.svelte";
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  let tag = $state("");
  let name = $state("");
  let kind = $state("");
  let owner = $state("");
  let problem = $state<string | null>(null);
  let saved = $state("");
  let busy = $state(false);

  async function add(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    saved = "";
    try {
      await api("/assets", {
        method: "POST",
        body: {
          tag: tag.trim(),
          name: name.trim(),
          kind: kind.trim(),
          owner: owner.trim() || null,
        },
      });
      saved = `Asset "${tag.trim()}" added.`;
      tag = name = kind = owner = "";
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }
</script>

<h1>Assets</h1>
<div class="table-scroll">
  <table>
    <caption>Assets</caption>
    <thead>
      <tr>
        <th scope="col">Tag</th><th scope="col">Name</th><th scope="col">
          Kind
        </th><th scope="col">Owner</th>
      </tr>
    </thead>
    <tbody>
      {#each data.assets.rows as asset (asset.id)}
        <tr>
          <th scope="row">{asset.tag}</th><td>{asset.name}</td><td>
            {asset.kind}
          </td><td>{asset.owner ?? ""}</td>
        </tr>
      {:else}
        <tr><td colspan="4">No assets yet.</td></tr>
      {/each}
    </tbody>
  </table>
</div>
<Pages
  name="assets"
  path="/admin/assets"
  page={data.assets.page}
  more={data.assets.more}
/>

<h2>Add an asset</h2>
<ErrorNotice message={problem} />
<p role="status">{saved}</p>
<form onsubmit={add} class="stack">
  <label class="field">Tag <input required bind:value={tag} /></label>
  <label class="field">Name <input required bind:value={name} /></label>
  <label class="field">Kind <input required bind:value={kind} /></label>
  <label class="field">
    Owner (user id, optional) <input bind:value={owner} />
  </label>
  <div>
    <button type="submit" class="button primary" disabled={busy}>
      Add asset
    </button>
  </div>
</form>
