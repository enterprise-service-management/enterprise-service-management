<script lang="ts">
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import type { Webhook } from "#lib/api/types.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  // Must match EVENTS in the service's src/routes/admin.rs.
  const events = [
    "case.created",
    "case.status_changed",
    "task.completed",
    "approval.decided",
    "sla.escalated",
  ];
  let editing = $state<string | null>(null);
  let url = $state("");
  let chosen = $state<string[]>([]);
  let secret = $state("");
  let problem = $state<string | null>(null);
  let saved = $state("");
  let busy = $state(false);

  function edit(hook: Webhook) {
    editing = hook.id;
    url = hook.url;
    chosen = [...hook.events];
    secret = "";
    problem = null;
    saved = "";
  }

  function reset() {
    editing = null;
    url = "";
    chosen = [];
    problem = null;
  }

  async function run(work: () => Promise<void>) {
    busy = true;
    problem = null;
    saved = "";
    try {
      await work();
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    secret = "";
    await run(async () => {
      const body = { url: url.trim(), events: $state.snapshot(chosen) };
      if (editing) {
        await api(`/webhooks/${editing}`, { method: "PUT", body });
        saved = "Webhook saved.";
      } else {
        const made = await api<{ id: string; secret: string }>("/webhooks", {
          method: "POST",
          body,
        });
        secret = made.secret;
        saved = "Webhook added.";
      }
      reset();
    });
  }

  async function remove(hook: Webhook) {
    if (!confirm(`Stop sending events to ${hook.url}?`)) return;
    secret = "";
    await run(async () => {
      await api(`/webhooks/${hook.id}`, { method: "DELETE" });
      if (editing === hook.id) reset();
      saved = "Webhook removed.";
    });
  }
</script>

<h1>Webhooks</h1>
<p>Signed events sent to other systems. They carry ids, never case content.</p>
<ErrorNotice message={problem} />
<p role="status">{saved}</p>
{#if secret}
  <div class="card">
    <label class="field">
      Signing secret <input readonly value={secret} />
    </label>
    <p>Copy it now. It is not shown again.</p>
  </div>
{/if}
<div class="table-scroll">
  <table>
    <caption>Webhooks</caption>
    <thead>
      <tr>
        <th scope="col">Address</th><th scope="col">Events</th><th scope="col">
          Action
        </th>
      </tr>
    </thead>
    <tbody>
      {#each data.webhooks as hook (hook.id)}
        <tr>
          <th scope="row">{hook.url}</th><td>{hook.events.join(", ")}</td><td>
            <div class="row">
              <button
                type="button"
                class="button"
                disabled={busy}
                aria-label="Edit {hook.url}"
                onclick={() => edit(hook)}
              >
                Edit
              </button>
              <button
                type="button"
                class="button"
                disabled={busy}
                aria-label="Remove {hook.url}"
                onclick={() => remove(hook)}
              >
                Remove
              </button>
            </div>
          </td>
        </tr>
      {:else}
        <tr><td colspan="3">No webhooks yet.</td></tr>
      {/each}
    </tbody>
  </table>
</div>

<h2>{editing ? "Edit webhook" : "Add a webhook"}</h2>
{#if editing}
  <p>The existing signing secret is kept and is not shown again.</p>
{/if}
<form onsubmit={save} class="stack">
  <label class="field">
    Address (https) <input type="url" required bind:value={url} />
  </label>
  <fieldset>
    <legend>Events</legend>
    {#each events as name (name)}
      <label>
        <input type="checkbox" value={name} bind:group={chosen} />
        {name}
      </label>
    {/each}
  </fieldset>
  <div class="row">
    <button
      type="submit"
      class="button primary"
      disabled={busy || chosen.length === 0}
    >
      {editing ? "Save webhook" : "Add webhook"}
    </button>
    {#if editing}
      <button type="button" class="button" disabled={busy} onclick={reset}>
        Cancel
      </button>
    {/if}
  </div>
</form>
