<script lang="ts">
  import Pages from "#lib/components/Pages.svelte";
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import type {
    Asset,
    AssetDependencies,
    CaseHeading,
  } from "#lib/api/types.js";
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
  let maintenanceMode = $state(false);
  let retired = $state(false);
  let problem = $state<string | null>(null);
  let saved = $state("");
  let busy = $state(false);
  let inspecting = $state<Asset | null>(null);
  let relatedCases = $state<CaseHeading[]>([]);
  let depAsset = $state<Asset | null>(null);
  let deps = $state<AssetDependencies | null>(null);
  let depTarget = $state("");
  let depRelation = $state("depends_on");

  async function inspectDeps(asset: Asset) {
    busy = true;
    problem = null;
    try {
      deps = await api<AssetDependencies>(`/assets/${asset.id}/dependencies`);
      depAsset = asset;
      depTarget = "";
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function addDep(event: SubmitEvent) {
    event.preventDefault();
    if (!depAsset || !depTarget) return;
    busy = true;
    problem = null;
    try {
      await api(`/assets/${depAsset.id}/dependencies`, {
        method: "POST",
        body: { depends_on: depTarget, relation: depRelation },
      });
      deps = await api<AssetDependencies>(
        `/assets/${depAsset.id}/dependencies`,
      );
      depTarget = "";
      saved = `Dependency saved for "${depAsset.tag}".`;
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function removeDep(targetId: string) {
    if (!depAsset) return;
    busy = true;
    problem = null;
    try {
      await api(`/assets/${depAsset.id}/dependencies/${targetId}`, {
        method: "DELETE",
      });
      deps = await api<AssetDependencies>(
        `/assets/${depAsset.id}/dependencies`,
      );
      saved = `Dependency removed from "${depAsset.tag}".`;
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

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
    maintenanceMode = Boolean(asset.maintenance_mode);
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
    maintenanceMode = false;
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
      maintenance_mode: maintenanceMode,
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
<form method="GET" class="row" aria-label="Filter assets">
  <label class="field">
    Filter kind
    <input name="kind" value={data.filters.kind} placeholder="e.g. laptop" />
  </label>
  <label class="field">
    Filter site
    <input name="site" value={data.filters.site} placeholder="e.g. Cardiff" />
  </label>
  <label class="field">
    Filter maintenance
    <select name="maintenance" value={data.filters.maintenance}>
      <option value="">Any</option>
      <option value="true">In maintenance</option>
      <option value="false">Normal</option>
    </select>
  </label>
  <button type="submit" class="button">Filter</button>
  {#if data.filters.kind || data.filters.site || data.filters.maintenance}
    <a class="button" href="/admin/assets">Clear</a>
  {/if}
</form>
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
            {asset.retired
              ? "Retired"
              : asset.maintenance_mode
                ? "Maintenance"
                : "Active"}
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
              <button
                type="button"
                class="button"
                disabled={busy}
                aria-label="Dependencies for {asset.tag}"
                onclick={() => inspectDeps(asset)}
              >
                Dependencies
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

{#if depAsset && deps}
  <section class="card stack" aria-labelledby="asset-deps-heading">
    <h2 id="asset-deps-heading">
      Dependencies for {depAsset.tag} ({depAsset.name})
    </h2>
    <div class="split-pane">
      <div>
        <h3>Depends on (upstream)</h3>
        <ul>
          {#each deps.depends_on as d (d.id)}
            <li>
              <strong>{d.tag}</strong> ({d.name}, {words(d.relation)})
              <button
                type="button"
                class="button"
                disabled={busy}
                onclick={() => removeDep(d.id)}
              >
                Remove
              </button>
            </li>
          {:else}
            <li>No upstream dependencies.</li>
          {/each}
        </ul>
      </div>
      <div>
        <h3>Depended on by (downstream impact)</h3>
        <ul>
          {#each deps.depended_on_by as d (d.id)}
            <li>
              <strong>{d.tag}</strong> ({d.name}, {words(d.relation)})
            </li>
          {:else}
            <li>No downstream assets depend on this asset.</li>
          {/each}
        </ul>
      </div>
    </div>
    <form onsubmit={addDep} class="row">
      <label class="field">
        Upstream asset
        <select required bind:value={depTarget}>
          <option value="">Choose an asset</option>
          {#each data.assets.rows.filter((a) => a.id !== depAsset?.id) as candidate (candidate.id)}
            <option value={candidate.id}>
              {candidate.tag} — {candidate.name}
            </option>
          {/each}
        </select>
      </label>
      <label class="field">
        Relation
        <select bind:value={depRelation}>
          <option value="depends_on">Depends on</option>
          <option value="hosted_on">Hosted on</option>
          <option value="powered_by">Powered by</option>
          <option value="connected_to">Connected to</option>
        </select>
      </label>
      <button type="submit" class="button" disabled={busy}>
        Add dependency
      </button>
      <button type="button" class="button" onclick={() => (depAsset = null)}>
        Close dependencies
      </button>
    </form>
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
  <label>
    <input type="checkbox" bind:checked={maintenanceMode} /> Maintenance mode (planned
    servicing window)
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
