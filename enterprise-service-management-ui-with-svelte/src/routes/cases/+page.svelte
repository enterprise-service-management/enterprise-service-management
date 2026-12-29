<script lang="ts">
  import { goto, invalidateAll } from "$app/navigation";
  import type {
    DataGridColumn,
    DataGridCellContext,
  } from "@lilydesignsystem/svelte-data-grid";
  import { api, messageOf } from "#lib/api/client.js";
  import type { CaseHeading, Priority, Status } from "#lib/api/types.js";
  import DataTable from "#lib/components/DataTable.svelte";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import {
    canInlineTriage,
    canReprioritise,
    listQuery,
    triageStatusChoices,
  } from "#lib/case-view.js";
  import { dateTime, words } from "#lib/format.js";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  let status = $derived(data.filter.status);
  let queue = $derived(data.filter.queue);
  let kind = $derived(data.filter.kind ?? "");
  let mine = $derived(data.filter.mine);
  let busyId = $state<string | null>(null);
  let problem = $state<string | null>(null);
  let notice = $state<string | null>(null);

  const priorities: Priority[] = ["low", "normal", "high", "urgent"];
  const showTriage = $derived(Boolean(data.me && data.me.departments.length));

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

  async function triage(
    row: CaseHeading,
    patch: { assignee?: string; priority?: Priority; status?: Status },
  ) {
    busyId = row.id;
    problem = null;
    notice = null;
    try {
      await api(`/cases/${row.id}`, { method: "PATCH", body: patch });
      await invalidateAll();
      notice = `Case ${row.number} updated.`;
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busyId = null;
    }
  }

  function asCase(row: Record<string, unknown>): CaseHeading {
    return row as unknown as CaseHeading;
  }

  const baseColumns: DataGridColumn[] = [
    { id: "number", header: "Number" },
    { id: "kind", header: "Kind", format: (v) => words(String(v)) },
    { id: "subject", header: "Subject", cell: subjectCell },
    { id: "status", header: "Status", format: (v) => words(String(v)) },
    { id: "priority", header: "Priority", format: (v) => words(String(v)) },
    { id: "department", header: "Department" },
    { id: "queue", header: "Queue" },
    {
      id: "assignee",
      header: "Assignee",
      format: (v) => (v ? String(v) : "Unassigned"),
    },
    {
      id: "resolve_due",
      header: "Resolve by",
      format: (v) => dateTime(v as string | null),
    },
  ];

  const columns = $derived<DataGridColumn[]>(
    showTriage
      ? [...baseColumns, { id: "triage", header: "Triage", cell: triageCell }]
      : baseColumns,
  );
</script>

{#snippet subjectCell({ row }: DataGridCellContext)}
  <a href="/cases/{row.id}">
    {#if row.major_incident}<strong>[Major]</strong>
    {/if}{row.subject}
  </a>
{/snippet}

{#snippet triageCell({ row }: DataGridCellContext)}
  {#if canInlineTriage(asCase(row), data.me)}
    <div class="triage-inline">
      {#if data.me && asCase(row).assignee !== data.me.sub}
        <button
          type="button"
          class="button"
          aria-label="Take case {asCase(row).number}"
          disabled={busyId === asCase(row).id}
          onclick={() => triage(asCase(row), { assignee: data.me!.sub })}
        >
          Take
        </button>
      {/if}
      {#if canReprioritise(asCase(row).status)}
        <select
          aria-label="Priority for case {asCase(row).number}"
          value={asCase(row).priority}
          disabled={busyId === asCase(row).id}
          onchange={(e) => {
            const item = asCase(row);
            const value = e.currentTarget.value as Priority;
            if (value !== item.priority) void triage(item, { priority: value });
          }}
        >
          {#each priorities as p (p)}
            <option value={p}>{words(p)}</option>
          {/each}
        </select>
      {/if}
      <select
        aria-label="Status for case {asCase(row).number}"
        value={asCase(row).status}
        disabled={busyId === asCase(row).id}
        onchange={(e) => {
          const item = asCase(row);
          const value = e.currentTarget.value as Status;
          if (value !== item.status) void triage(item, { status: value });
        }}
      >
        <option value={asCase(row).status}>{words(asCase(row).status)}</option>
        {#each triageStatusChoices(asCase(row).status) as s (s)}
          <option value={s}>{words(s)}</option>
        {/each}
      </select>
    </div>
  {:else}
    <span class="muted">—</span>
  {/if}
{/snippet}

<h1>Cases</h1>
<ErrorNotice message={problem} />
{#if notice}
  <p role="status">{notice}</p>
{/if}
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
