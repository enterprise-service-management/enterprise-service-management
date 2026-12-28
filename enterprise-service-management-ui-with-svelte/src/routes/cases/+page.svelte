<script lang="ts">
  import { goto } from "$app/navigation";
  import type {
    DataGridColumn,
    DataGridCellContext,
  } from "@lilydesignsystem/svelte-data-grid";
  import DataTable from "#lib/components/DataTable.svelte";
  import { listQuery } from "#lib/case-view.js";
  import { dateTime, words } from "#lib/format.js";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  // svelte-ignore state_referenced_locally
  let status = $state(data.filter.status);
  // svelte-ignore state_referenced_locally
  let queue = $state(data.filter.queue);
  // svelte-ignore state_referenced_locally
  let mine = $state(data.filter.mine);

  function apply(event: SubmitEvent) {
    event.preventDefault();
    // New filters start again at the first page.
    void goto(`/cases${listQuery({ status, queue: queue.trim(), mine }, 1)}`, {
      invalidateAll: true,
    });
  }

  const columns: DataGridColumn[] = [
    { id: "number", header: "Number" },
    { id: "subject", header: "Subject", cell: subjectCell },
    { id: "status", header: "Status", format: (v) => words(String(v)) },
    { id: "priority", header: "Priority", format: (v) => words(String(v)) },
    { id: "department", header: "Department" },
    { id: "queue", header: "Queue" },
    {
      id: "resolve_due",
      header: "Resolve by",
      format: (v) => dateTime(v as string | null),
    },
  ];
</script>

{#snippet subjectCell({ row }: DataGridCellContext)}
  <a href="/cases/{row.id}">{row.subject}</a>
{/snippet}

<h1>Cases</h1>
<form onsubmit={apply} class="row">
  <label class="field">
    Status
    <select bind:value={status}>
      <option value="">Any</option>
      {#each ["new", "in_progress", "waiting", "resolved", "closed", "rejected", "cancelled"] as s (s)}
        <option value={s}>{words(s)}</option>
      {/each}
    </select>
  </label>
  <label class="field">
    Queue
    <input bind:value={queue} />
  </label>
  <label>
    <input type="checkbox" bind:checked={mine} />
    Only my requests
  </label>
  <button type="submit" class="button">Apply filters</button>
</form>

<DataTable
  label="Cases, most urgent first"
  {columns}
  rows={data.cases}
  rowId={(r) => String(r.id)}
  emptyText="No cases match."
/>
{#if data.page > 1 || data.more}
  <nav aria-label="Pages of cases" class="row">
    {#if data.page > 1}
      <a href="/cases{listQuery(data.filter, data.page - 1)}">Previous page</a>
    {/if}
    <span>Page {data.page}</span>
    {#if data.more}
      <a href="/cases{listQuery(data.filter, data.page + 1)}">Next page</a>
    {/if}
  </nav>
{/if}
