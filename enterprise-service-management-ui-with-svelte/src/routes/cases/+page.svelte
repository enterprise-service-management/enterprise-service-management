<script lang="ts">
  import { goto } from "$app/navigation";
  import { SvelteURLSearchParams } from "svelte/reactivity";
  import type {
    DataGridColumn,
    DataGridCellContext,
  } from "@lilydesignsystem/svelte-data-grid";
  import DataTable from "#lib/components/DataTable.svelte";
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
    const query = new SvelteURLSearchParams();
    if (status) query.set("status", status);
    if (queue.trim()) query.set("queue", queue.trim());
    if (mine) query.set("mine", "true");
    void goto(`/cases${query.size ? `?${query}` : ""}`, {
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
{#if data.cases.length >= 200}<p>
    Only the first 200 cases are shown. Narrow the filters to see others.
  </p>{/if}
