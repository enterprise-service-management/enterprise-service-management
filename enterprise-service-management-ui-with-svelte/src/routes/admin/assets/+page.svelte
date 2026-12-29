<script lang="ts">
  import Pages from "#lib/components/Pages.svelte";
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import type { Asset } from "#lib/api/types.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  let editing = $state<string | null>(null);
  let tag = $state("");
  let name = $state("");
  let kind = $state("");
  let owner = $state("");
  let retired = $state(false);
  let problem = $state<string | null>(null);
  let saved = $state("");
  let busy = $state(false);

  function edit(asset: Asset) {
    editing = asset.id;
    tag = asset.tag;
    name = asset.name;
    kind = asset.kind;
    owner = asset.owner ?? "";
    retired = Boolean(asset.retired);
    problem = null;
    saved = "";
  }

  function reset() {
    editing = null;
    tag = name = kind = owner = "";
    retired = false;
    problem = null;
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    saved = "";
    const trimmedTag = tag.trim();
    const body = {
      tag: trimmedTag,
      name: name.trim(),
      kind: kind.trim(),
      owner: owner.trim() || null,
    };
    try {
      if (editing) {
        await api(`/assets/${editing}`, {
          method: "PUT",
          body: { ...body, retired },
        });
        saved = `Asset "${trimmedTag}" saved.`;
      } else {
        await api("/assets", { method: "POST", body });
        saved = `Asset "${trimmedTag}" added.`;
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

<h1>Assets</h1>
<div class="table-scroll">
  <table>
    <caption>Assets</caption>
    <thead>
      <tr>
        <th scope="col">Tag</th><th scope="col">Name</th><th scope="col">
          Kind
        </th><th scope="col">Owner</th><th scope="col">Status</th><th
          scope="col"
        >
          Action
        </th>
      </tr>
    </thead>
    <tbody>
      {#each data.assets.rows as asset (asset.id)}
        <tr>
          <th scope="row">{asset.tag}</th><td>{asset.name}</td><td>
            {asset.kind}
          </td><td>{asset.owner ?? ""}</td><td>
            {asset.retired ? "Retired" : "Active"}
          </td><td>
            <button
              type="button"
              class="button"
              disabled={busy}
              aria-label="Edit {asset.tag}"
              onclick={() => edit(asset)}
            >
              Edit
            </button>
          </td>
        </tr>
      {:else}
        <tr><td colspan="6">No assets yet.</td></tr>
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

<h2>{editing ? "Edit asset" : "Add an asset"}</h2>
<ErrorNotice message={problem} />
<p role="status">{saved}</p>
<form onsubmit={save} class="stack">
  <label class="field">Tag <input required bind:value={tag} /></label>
  <label class="field">Name <input required bind:value={name} /></label>
  <label class="field">Kind <input required bind:value={kind} /></label>
  <label class="field">
    Owner (user id, optional) <input bind:value={owner} />
  </label>
  {#if editing}
    <label>
      <input type="checkbox" bind:checked={retired} /> Retired (cannot be attached
      to new cases)
    </label>
  {/if}
  <div class="row">
    <button type="submit" class="button primary" disabled={busy}>
      {editing ? "Save asset" : "Add asset"}
    </button>
    {#if editing}
      <button type="button" class="button" disabled={busy} onclick={reset}>
        Cancel
      </button>
    {/if}
  </div>
</form>
