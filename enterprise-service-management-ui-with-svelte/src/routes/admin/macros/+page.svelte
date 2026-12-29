<script lang="ts">
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import type { AgentMacro } from "#lib/api/types.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import { words } from "#lib/format.js";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  let editing = $state<string | null>(null);
  let department = $state("");
  let name = $state("");
  let body = $state("");
  let targetStatus = $state("");
  let internal = $state(false);
  let problem = $state<string | null>(null);
  let saved = $state<string | null>(null);
  let busy = $state(false);

  function startEdit(macro: AgentMacro) {
    editing = macro.id;
    department = macro.department;
    name = macro.name;
    body = macro.body;
    targetStatus = macro.target_status ?? "";
    internal = macro.internal;
    problem = null;
    saved = null;
  }

  function reset() {
    editing = null;
    department = "";
    name = "";
    body = "";
    targetStatus = "";
    internal = false;
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    saved = null;
    const payload = {
      department,
      name: name.trim(),
      body: body.trim(),
      target_status: targetStatus || null,
      internal,
    };
    try {
      if (editing) {
        await api(`/macros/${editing}`, { method: "PUT", body: payload });
        saved = "Macro updated.";
      } else {
        await api("/macros", { method: "POST", body: payload });
        saved = "Macro added.";
      }
      reset();
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function remove(macro: AgentMacro) {
    if (!confirm(`Delete macro “${macro.name}”?`)) return;
    busy = true;
    problem = null;
    saved = null;
    try {
      await api(`/macros/${macro.id}`, { method: "DELETE" });
      if (editing === macro.id) reset();
      saved = "Macro deleted.";
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }
</script>

<h1>Agent macros</h1>
<ErrorNotice message={problem} />
{#if saved}<p role="status">{saved}</p>{/if}

<form onsubmit={save} class="stack card">
  <h2>{editing ? "Edit macro" : "Add a macro"}</h2>
  <div class="row">
    <label class="field">
      Department
      <select bind:value={department} required>
        <option value="">Choose one</option>
        {#each data.departments as d (d.key)}
          <option value={d.key}>{d.name}</option>
        {/each}
      </select>
    </label>
    <label class="field">
      Name
      <input bind:value={name} required maxlength="120" />
    </label>
    <label class="field">
      Suggested status
      <select bind:value={targetStatus}>
        <option value="">None</option>
        <option value="in_progress">In progress</option>
        <option value="waiting">Waiting</option>
        <option value="resolved">Resolved</option>
      </select>
    </label>
  </div>
  <label class="field">
    Response text
    <textarea rows="3" bind:value={body} required maxlength="10000"></textarea>
  </label>
  <label>
    <input type="checkbox" bind:checked={internal} />
    Internal note by default
  </label>
  <div class="row">
    <button type="submit" class="button primary" disabled={busy}>
      {editing ? "Save macro" : "Add macro"}
    </button>
    {#if editing}
      <button type="button" class="button" onclick={reset} disabled={busy}>
        Cancel
      </button>
    {/if}
  </div>
</form>

<h2>Saved macros</h2>
{#each data.macros as macro (macro.id)}
  <article class="card stack">
    <div class="row">
      <strong>{macro.name}</strong>
      <span class="muted">
        {macro.department}
        {#if macro.target_status}· {words(macro.target_status)}{/if}
        {#if macro.internal}· Internal{/if}
      </span>
    </div>
    <pre>{macro.body}</pre>
    <div class="row">
      <button
        type="button"
        class="button"
        aria-label="Edit {macro.name}"
        disabled={busy}
        onclick={() => startEdit(macro)}
      >
        Edit
      </button>
      {#if data.me?.admin}
        <button
          type="button"
          class="button"
          aria-label="Delete {macro.name}"
          disabled={busy}
          onclick={() => remove(macro)}
        >
          Delete
        </button>
      {/if}
    </div>
  </article>
{:else}
  <p>No macros yet.</p>
{/each}
