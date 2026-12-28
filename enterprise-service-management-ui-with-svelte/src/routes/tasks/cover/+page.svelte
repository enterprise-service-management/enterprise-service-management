<script lang="ts">
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import type { ApprovalCover } from "#lib/api/types.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import { dateTime } from "#lib/format.js";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();
  const teams = $derived(data.me?.departments ?? []);
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  let selected = $state("");
  const department = $derived(selected || teams[0]);
  const replacing = $derived(
    data.covers.some((c) => c.department === department),
  );
  let deputy = $state("");
  let start = $state("");
  let end = $state("");
  let busy = $state(false);
  let problem = $state<string | null>(null);
  let saved = $state("");

  async function change(cover?: ApprovalCover) {
    busy = true;
    problem = null;
    saved = "";
    try {
      if (cover) {
        await api(`/approval-cover/${cover.id}/revoke`, { method: "POST" });
        saved = "Cover revoked.";
      } else {
        await api("/approval-cover", {
          method: "PUT",
          body: {
            department,
            deputy: deputy.trim(),
            starts_at: start ? new Date(start).toISOString() : undefined,
            ends_at: new Date(end).toISOString(),
          },
        });
        deputy = start = end = "";
        saved = "Cover saved.";
      }
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }
</script>

<a href="/tasks">Back to tasks</a>
<h1>Approval cover</h1>
<p>
  A deputy in your department can decide approvals assigned to you, including
  those already waiting. You can still decide them yourself. Neither of you can
  approve your own requests.
</p>
<p>All times are local to {zone}.</p>
<ErrorNotice message={problem} />
<p role="status">{saved}</p>
<h2>Current and scheduled cover</h2>
{#each data.covers as cover (cover.id)}
  <div class="card">
    <p>
      <strong>{cover.deputy}</strong> covers {cover.department} from
      {dateTime(cover.starts_at)} until {dateTime(cover.ends_at)}.
    </p>
    <button
      type="button"
      class="button"
      disabled={busy}
      onclick={() => change(cover)}
    >
      Revoke cover for {cover.department}
    </button>
  </div>
{:else}
  <p>You have no cover arranged.</p>
{/each}
{#if teams.length}
  <h2>Arrange cover</h2>
  <form
    onsubmit={(event) => {
      event.preventDefault();
      void change();
    }}
  >
    <div class="row">
      <label class="field">
        Department
        <select
          required
          value={department}
          onchange={(event) => (selected = event.currentTarget.value)}
        >
          {#each teams as team (team)}<option value={team}>
              {team}
            </option>{/each}
        </select>
      </label>
      <label class="field">
        Deputy's subject id
        <input required maxlength="200" bind:value={deputy} />
      </label>
    </div>
    <div class="row">
      <label class="field">
        Start (leave blank for now)
        <input type="datetime-local" bind:value={start} />
      </label>
      <label class="field">
        End
        <input type="datetime-local" required bind:value={end} />
      </label>
    </div>
    <p>
      Check the id carefully. The service checks department membership when the
      deputy acts.
    </p>
    {#if replacing}
      <p>
        Saving ends your existing arrangement for {department} immediately, even if
        the new one starts later.
      </p>
    {/if}
    <button type="submit" class="button primary" disabled={busy}>
      {replacing ? "Replace cover" : "Save cover"}
    </button>
  </form>
{:else}
  <p>You need department membership to arrange cover.</p>
{/if}
