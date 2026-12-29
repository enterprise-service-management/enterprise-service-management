<script lang="ts">
  import Pages from "#lib/components/Pages.svelte";
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import type { Asset, CaseHeading } from "#lib/api/types.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import { words } from "#lib/format.js";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  let editing = $state<string | null>(null);
  let tag = $state("");
  let name = $state("");
  let kind = $state("");
  let owner = $state("");
  let site = $state("");
  let building = $state("");
  let maintenanceWindow = $state("");
  let accessClearance = $state("");
  let retired = $state(false);
  let problem = $state<string | null>(null);
  let saved = $state("");
  let busy = $state(false);
  let inspecting = $state<Asset | null>(null);
  let relatedCases = $state<CaseHeading[]>([]);

  async function inspect(asset: Asset) {
    busy = true;
    problem = null;
    try {
      relatedCases = await api<CaseHeading[]>(`/assets/${asset.id}/cases`);
      inspecting = asset;
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  function edit(asset: Asset) {
    editing = asset.id;
    tag = asset.tag;
    name = asset.name;
    kind = asset.kind;
    owner = asset.owner ?? "";
    site = asset.site ?? "";
    building = asset.building ?? "";
    maintenanceWindow = asset.maintenance_window ?? "";
    accessClearance = asset.access_clearance ?? "";
    retired = Boolean(asset.retired);
    problem = null;
    saved = "";
  }

  function reset() {
    editing = null;
    tag =
      name =
      kind =
      owner =
      site =
      building =
      maintenanceWindow =
      accessClearance =
        "";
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
      site: site.trim() || null,
      building: building.trim() || null,
      maintenance_window: maintenanceWindow.trim() || null,
      access_clearance: accessClearance.trim() || null,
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
        </th><th scope="col">Owner</th><th scope="col">Site / Building</th><th
          scope="col"
        >
          Clearance
        </th><th scope="col">Status</th><th scope="col">Action</th>
      </tr>
    </thead>
    <tbody>
      {#each data.assets.rows as asset (asset.id)}
        <tr>
          <th scope="row">{asset.tag}</th><td>{asset.name}</td><td>
            {asset.kind}
          </td><td>{asset.owner ?? ""}</td><td>
            {[asset.site, asset.building].filter(Boolean).join(" / ")}
          </td><td>{asset.access_clearance ?? ""}</td><td>
            {asset.retired ? "Retired" : "Active"}
          </td><td>
            <div class="row">
              <button
                type="button"
                class="button"
                disabled={busy}
                aria-label="Edit {asset.tag}"
                onclick={() => edit(asset)}
              >
                Edit
              </button>
              <button
                type="button"
                class="button"
                disabled={busy}
                aria-label="Cases for {asset.tag}"
                onclick={() => inspect(asset)}
              >
                Cases
              </button>
            </div>
          </td>
        </tr>
      {:else}
        <tr><td colspan="8">No assets yet.</td></tr>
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

{#if inspecting}
  <section class="card" aria-labelledby="asset-cases-heading">
    <h2 id="asset-cases-heading">
      Visible cases for {inspecting.tag} ({inspecting.name})
    </h2>
    <p>Only cases you may see are listed.</p>
    <ul>
      {#each relatedCases as c (c.id)}
        <li>
          <a href="/cases/{c.id}">Case {c.number}: {c.subject}</a> ({words(
            c.status,
          )}, {words(c.priority)})
        </li>
      {:else}
        <li>No visible cases attached.</li>
      {/each}
    </ul>
    <button type="button" class="button" onclick={() => (inspecting = null)}>
      Close cases
    </button>
  </section>
{/if}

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
  <label class="field">
    Site (optional) <input bind:value={site} maxlength="200" />
  </label>
  <label class="field">
    Building (optional) <input bind:value={building} maxlength="200" />
  </label>
  <label class="field">
    Maintenance window (optional)
    <input bind:value={maintenanceWindow} maxlength="200" />
  </label>
  <label class="field">
    Physical access clearance (optional)
    <input bind:value={accessClearance} maxlength="200" />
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
