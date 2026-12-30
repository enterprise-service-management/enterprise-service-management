<script lang="ts">
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import { dateTime, words } from "#lib/format.js";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  let name = $state("");
  let startsAt = $state("2027-12-20T00:00");
  let endsAt = $state("2028-01-03T23:59");
  let reason = $state("");
  let busy = $state(false);
  let problem = $state<string | null>(null);
  let saved = $state("");

  function toRfc3339(raw: string): string {
    return raw.includes("Z") || /[+-]\d\d:\d\d$/.test(raw) ? raw : `${raw}:00Z`;
  }

  async function addFreeze(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    saved = "";
    try {
      await api("/change-freezes", {
        method: "POST",
        body: {
          name: name.trim(),
          starts_at: toRfc3339(startsAt),
          ends_at: toRfc3339(endsAt),
          reason: reason.trim(),
        },
      });
      saved = `Added freeze window "${name.trim()}".`;
      name = "";
      reason = "";
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function removeFreeze(id: string, label: string) {
    busy = true;
    problem = null;
    saved = "";
    try {
      await api(`/change-freezes/${id}`, { method: "DELETE" });
      saved = `Removed freeze window "${label}".`;
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }
</script>

<h1>Change calendar</h1>
<p>
  Scheduled visible changes alongside tenant change-freeze and blackout periods.
</p>
<ErrorNotice message={problem} />
{#if saved}<p role="status">{saved}</p>{/if}

<h2>Scheduled changes</h2>
<div class="table-scroll">
  <table>
    <caption>Scheduled changes</caption>
    <thead>
      <tr>
        <th scope="col">Case</th>
        <th scope="col">Type</th>
        <th scope="col">Department</th>
        <th scope="col">Status</th>
        <th scope="col">Planned start</th>
        <th scope="col">Planned end</th>
      </tr>
    </thead>
    <tbody>
      {#each data.calendar.changes as c (c.id)}
        <tr>
          <th scope="row">
            <a href="/cases/{c.id}">#{c.number}: {c.subject}</a>
          </th>
          <td>{c.change_type ? words(c.change_type) : "Normal"}</td>
          <td>{c.department}</td>
          <td>{words(c.status)}</td>
          <td>{dateTime(c.planned_start)}</td>
          <td>{dateTime(c.planned_end)}</td>
        </tr>
      {:else}
        <tr><td colspan="6">No scheduled changes yet.</td></tr>
      {/each}
    </tbody>
  </table>
</div>

<h2>Change freeze &amp; blackout windows</h2>
<div class="table-scroll">
  <table>
    <caption>Change freeze windows</caption>
    <thead>
      <tr>
        <th scope="col">Window</th>
        <th scope="col">Starts</th>
        <th scope="col">Ends</th>
        <th scope="col">Reason</th>
        {#if data.me?.admin}<th scope="col">Action</th>{/if}
      </tr>
    </thead>
    <tbody>
      {#each data.calendar.freezes as f (f.id)}
        <tr>
          <th scope="row">{f.name}</th>
          <td>{dateTime(f.starts_at)}</td>
          <td>{dateTime(f.ends_at)}</td>
          <td>{f.reason}</td>
          {#if data.me?.admin}
            <td>
              <button
                type="button"
                class="button"
                disabled={busy}
                aria-label="Remove freeze {f.name}"
                onclick={() => removeFreeze(f.id, f.name)}
              >
                Remove
              </button>
            </td>
          {/if}
        </tr>
      {:else}
        <tr>
          <td colspan={data.me?.admin ? 5 : 4}>No freeze windows defined.</td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>

{#if data.me?.admin}
  <h3>Add a change freeze window</h3>
  <form onsubmit={addFreeze} class="stack">
    <div class="row">
      <label class="field">
        Freeze name
        <input required maxlength="200" bind:value={name} />
      </label>
      <label class="field">
        Starts (UTC)
        <input type="datetime-local" required bind:value={startsAt} />
      </label>
      <label class="field">
        Ends (UTC)
        <input type="datetime-local" required bind:value={endsAt} />
      </label>
    </div>
    <label class="field">
      Reason (optional)
      <input maxlength="1000" bind:value={reason} />
    </label>
    <div>
      <button type="submit" class="button primary" disabled={busy}>
        Add freeze window
      </button>
    </div>
  </form>
{/if}
