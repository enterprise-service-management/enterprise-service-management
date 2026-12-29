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

  let status = $derived(data.filter.status);
  let queue = $derived(data.filter.queue);
  let kind = $derived(data.filter.kind ?? "");
  let mine = $derived(data.filter.mine);

  const quickViews = [
    { label: "All", filter: { status: "", queue: "", kind: "", mine: false } },
    {
      label: "My Work",
      filter: { status: "", queue: "", kind: "", mine: true },
    },
    {
      label: "Incidents",
      filter: { status: "", queue: "", kind: "incident", mine: false },
    },
    {
      label: "Requests",
      filter: { status: "", queue: "", kind: "request", mine: false },
    },
    {
      label: "Problems",
      filter: { status: "", queue: "", kind: "problem", mine: false },
    },
    {
      label: "Changes",
      filter: { status: "", queue: "", kind: "change", mine: false },
    },
  ];
  const isQuickActive = (f: { kind: string; mine: boolean }) =>
    !data.filter.status &&
    !data.filter.queue &&
    (data.filter.kind ?? "") === f.kind &&
    data.filter.mine === f.mine;

  function apply(event: SubmitEvent) {
    event.preventDefault();
    // New filters start again at the first page.
    void goto(
      `/cases${listQuery({ status, queue: queue.trim(), kind, mine }, 1)}`,
      {
        invalidateAll: true,
      },
    );
  }

  const columns: DataGridColumn[] = [
    { id: "number", header: "Number" },
    { id: "kind", header: "Kind", format: (v) => words(String(v)) },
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
<nav aria-label="Quick case views" class="action-bar">
  {#each quickViews as view (view.label)}
    <a
      class={["pill-action", isQuickActive(view.filter) && "pill-active"]}
      aria-current={isQuickActive(view.filter) ? "page" : undefined}
      href="/cases{listQuery(view.filter, 1)}"
    >
      {view.label}
    </a>
  {/each}
</nav>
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
    Kind
    <select bind:value={kind}>
      <option value="">Any</option>
      {#each ["request", "incident", "problem", "change"] as k (k)}
        <option value={k}>{words(k)}</option>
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
