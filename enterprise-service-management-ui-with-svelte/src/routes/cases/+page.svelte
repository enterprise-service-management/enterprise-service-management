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
  let assigned = $derived(Boolean(data.filter.assigned));
  let busyId = $state<string | null>(null);
  let problem = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let viewMode = $state<"table" | "board">("table");

  const boardColumns: { id: string; label: string; statuses: Status[] }[] = [
    { id: "new", label: "New", statuses: ["new"] },
    { id: "in_progress", label: "In progress", statuses: ["in_progress"] },
    { id: "waiting", label: "Waiting", statuses: ["waiting"] },
    {
      id: "done",
      label: "Resolved & closed",
      statuses: ["resolved", "closed", "rejected", "cancelled"],
    },
  ];

  const priorities: Priority[] = ["low", "normal", "high", "urgent"];
  const showTriage = $derived(Boolean(data.me && data.me.departments.length));

  const quickViews = [
    { label: "All", filter: { status: "", queue: "", kind: "", mine: false } },
    {
      label: "My Work",
      filter: {
        status: "",
        queue: "",
        kind: "",
        mine: false,
        assigned: true,
      },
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
  const isQuickActive = (f: {
    kind: string;
    mine: boolean;
    assigned?: boolean;
  }) =>
    !data.filter.status &&
    !data.filter.queue &&
    (data.filter.kind ?? "") === f.kind &&
    data.filter.mine === f.mine &&
    Boolean(data.filter.assigned) === Boolean(f.assigned);

  function apply(event: SubmitEvent) {
    event.preventDefault();
    // New filters start again at the first page.
    void goto(
      `/cases${listQuery({ status, queue: queue.trim(), kind, mine, assigned }, 1)}`,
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

  const boardGroups = $derived(
    boardColumns.map((col) => ({
      ...col,
      items: data.cases.filter((c) => col.statuses.includes(c.status)),
    })),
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
  <label>
    <input type="checkbox" bind:checked={assigned} />
    Assigned to me
  </label>
  <button type="submit" class="button">Apply filters</button>
</form>

<div role="group" aria-label="Case layout" class="action-bar">
  <button
    type="button"
    class={["pill-action", viewMode === "table" && "pill-active"]}
    aria-pressed={viewMode === "table"}
    onclick={() => (viewMode = "table")}
  >
    Table
  </button>
  <button
    type="button"
    class={["pill-action", viewMode === "board" && "pill-active"]}
    aria-pressed={viewMode === "board"}
    onclick={() => (viewMode = "board")}
  >
    Board
  </button>
</div>

{#if viewMode === "table"}
  <DataTable
    label="Cases, most urgent first"
    {columns}
    rows={data.cases}
    rowId={(r) => String(r.id)}
    emptyText="No cases match."
  />
{:else}
  <div class="kanban-board" role="region" aria-label="Cases by status">
    {#each boardGroups as col (col.id)}
      <section class="kanban-column" aria-labelledby="kanban-col-{col.id}">
        <h2 id="kanban-col-{col.id}">{col.label} ({col.items.length})</h2>
        <ul class="kanban-cards">
          {#each col.items as item (item.id)}
            <li class="kanban-card">
              <div>
                <a href="/cases/{item.id}">
                  <strong>#{item.number}</strong>
                  {#if item.major_incident}<strong>[Major]</strong>{/if}
                  {item.subject}
                </a>
              </div>
              <div class="case-meta-pills">
                <span class="meta-pill">{words(item.kind)}</span>
                <span class="meta-pill">{words(item.priority)}</span>
                <span class="meta-pill">{item.queue}</span>
              </div>
              <div class="muted">
                {item.assignee ? `Assigned: ${item.assignee}` : "Unassigned"}
                {#if item.resolve_due}
                  · Due {dateTime(item.resolve_due)}
                {/if}
              </div>
              {#if canInlineTriage(item, data.me)}
                <div class="triage-inline">
                  {#if data.me && item.assignee !== data.me.sub}
                    <button
                      type="button"
                      class="button"
                      aria-label="Take case {item.number}"
                      disabled={busyId === item.id}
                      onclick={() => triage(item, { assignee: data.me!.sub })}
                    >
                      Take
                    </button>
                  {/if}
                  <select
                    aria-label="Move case {item.number} to status"
                    value={item.status}
                    disabled={busyId === item.id}
                    onchange={(e) => {
                      const value = e.currentTarget.value as Status;
                      if (value !== item.status)
                        void triage(item, { status: value });
                    }}
                  >
                    <option value={item.status}>{words(item.status)}</option>
                    {#each triageStatusChoices(item.status) as s (s)}
                      <option value={s}>{words(s)}</option>
                    {/each}
                  </select>
                </div>
              {/if}
            </li>
          {:else}
            <li class="muted">No cases.</li>
          {/each}
        </ul>
      </section>
    {/each}
  </div>
{/if}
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
