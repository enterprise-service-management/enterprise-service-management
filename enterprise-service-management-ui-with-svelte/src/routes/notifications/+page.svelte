<script lang="ts">
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import { notificationText } from "#lib/case-view.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import Pages from "#lib/components/Pages.svelte";
  import { dateTime } from "#lib/format.js";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();
  let problem = $state<string | null>(null);
  let busy = $state(false);
  let result = $state("");

  async function refresh(id?: string) {
    busy = true;
    problem = null;
    result = "";
    try {
      if (id) await api(`/notifications/${id}/read`, { method: "POST" });
      await invalidateAll();
      result = id ? "Notification marked as read." : "Notifications refreshed.";
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }
</script>

<h1>Notifications</h1>
<button type="button" class="button" disabled={busy} onclick={() => refresh()}>
  Refresh
</button>
<p role="status">{result}</p>
<ErrorNotice message={problem} />

{#if data.inbox.rows.length}
  <ol class="inbox">
    {#each data.inbox.rows as entry (entry.id)}
      <li>
        <div>
          <a href="/cases/{entry.case_id}">Case {entry.case_number}</a>
          <span>{notificationText(entry)}</span>
          <time datetime={entry.created_at}>{dateTime(entry.created_at)}</time>
        </div>
        {#if entry.read}
          <span>Read</span>
        {:else}
          <strong>Unread</strong>
          <button
            type="button"
            class="button"
            disabled={busy}
            aria-label="Mark as read for case {entry.case_number}, {notificationText(
              entry,
            )}, {dateTime(entry.created_at)}"
            onclick={() => refresh(entry.id)}
          >
            Mark as read
          </button>
        {/if}
      </li>
    {/each}
  </ol>
{:else}
  <p>No notifications on this page.</p>
{/if}
<Pages
  name="notifications"
  path="/notifications"
  page={data.inbox.page}
  more={data.inbox.more}
/>

<style>
  .inbox {
    max-width: 56rem;
    list-style: none;
    padding: 0;
  }
  li {
    padding: 1rem 0;
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.75rem;
    border-bottom: 1px solid var(--esm-border);
  }
  li div {
    display: grid;
    gap: 0.25rem;
    flex: 1 1 16rem;
    justify-items: start;
  }
  a {
    min-height: 24px;
    font-weight: 600;
  }
  time {
    font-size: 0.9rem;
  }
</style>
