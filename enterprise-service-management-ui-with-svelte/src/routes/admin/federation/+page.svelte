<script lang="ts">
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import type { FederationPeer } from "#lib/api/types.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  let peerKey = $state("");
  let name = $state("");
  let remoteTenant = $state("");
  let defaultCatalogueKey = $state("");
  let endpointUrl = $state("");
  let secretInput = $state("");
  let shownSecret = $state<string | null>(null);
  let problem = $state<string | null>(null);
  let notice = $state("");
  let busy = $state(false);

  async function addPeer(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    notice = "";
    shownSecret = null;
    try {
      const created = await api<{
        id: string;
        peer_key: string;
        secret: string;
      }>("/federation/peers", {
        method: "POST",
        body: {
          peer_key: peerKey.trim(),
          name: name.trim(),
          remote_tenant: remoteTenant.trim(),
          default_catalogue_key: defaultCatalogueKey,
          endpoint_url: endpointUrl.trim() || null,
          secret: secretInput.trim() || null,
        },
      });
      shownSecret = created.secret;
      notice = `Registered federation peer "${created.peer_key}". Copy the signing secret now — it will not be shown again.`;
      peerKey = name = remoteTenant = endpointUrl = secretInput = "";
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function removePeer(peer: FederationPeer) {
    if (!confirm(`Remove federation peer "${peer.name}"?`)) return;
    busy = true;
    problem = null;
    notice = "";
    shownSecret = null;
    try {
      await api(`/federation/peers/${peer.id}`, { method: "DELETE" });
      notice = `Removed federation peer "${peer.peer_key}".`;
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }
</script>

<h1>Federation peers</h1>
<p>
  Allow-listed partner tenants or ESM instances for signed cross-entity case
  brokering under forced row-level security. Internal notes are never shared.
</p>
<ErrorNotice message={problem} />
{#if notice}<p role="status">{notice}</p>{/if}
{#if shownSecret}
  <div class="card">
    <strong>Signing secret (shown once):</strong>
    <code>{shownSecret}</code>
  </div>
{/if}

{#if data.peers.length > 0}
  <table class="card">
    <thead>
      <tr>
        <th scope="col">Peer key</th>
        <th scope="col">Name</th>
        <th scope="col">Remote tenant</th>
        <th scope="col">Inbound catalogue</th>
        <th scope="col">Actions</th>
      </tr>
    </thead>
    <tbody>
      {#each data.peers as peer (peer.id)}
        <tr>
          <th scope="row">{peer.peer_key}</th>
          <td>{peer.name}</td>
          <td>{peer.remote_tenant}</td>
          <td>{peer.default_catalogue_key}</td>
          <td>
            <button
              type="button"
              class="button"
              disabled={busy}
              aria-label="Delete {peer.peer_key}"
              onclick={() => removePeer(peer)}
            >
              Delete
            </button>
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
{:else}
  <p>No federation peers configured yet.</p>
{/if}

<h2>Register a federation peer</h2>
<form onsubmit={addPeer} class="stack card">
  <div class="row">
    <label class="field">
      Peer key (lowercase slug)
      <input required bind:value={peerKey} placeholder="central-it" />
    </label>
    <label class="field">
      Partner name
      <input required bind:value={name} placeholder="Central Shared IT" />
    </label>
  </div>
  <div class="row">
    <label class="field">
      Remote tenant id
      <input required bind:value={remoteTenant} placeholder="central" />
    </label>
    <label class="field">
      Inbound default catalogue item
      <select required bind:value={defaultCatalogueKey}>
        <option value="">Choose one</option>
        {#each data.catalogue as item (item.key)}
          <option value={item.key}>{item.name} ({item.key})</option>
        {/each}
      </select>
    </label>
  </div>
  <div class="row">
    <label class="field">
      Remote endpoint URL (optional)
      <input
        type="url"
        bind:value={endpointUrl}
        placeholder="https://central.example.gov.uk/api/federation/inbound"
      />
    </label>
    <label class="field">
      Shared secret (optional, 16+ chars — leave blank to generate)
      <input bind:value={secretInput} autocomplete="off" />
    </label>
  </div>
  <div>
    <button type="submit" class="button primary" disabled={busy}>
      Register peer
    </button>
  </div>
</form>
