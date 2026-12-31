<script lang="ts">
  import type { DataGridColumn } from "@lilydesignsystem/svelte-data-grid";
  import { api, messageOf } from "#lib/api/client.js";
  import type {
    AuditAnchor,
    AuditEntry,
    DsarExport,
    Verification,
  } from "#lib/api/types.js";
  import { auditActor, auditDetail, tailHash } from "#lib/audit.js";
  import DataTable from "#lib/components/DataTable.svelte";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import { dateTime } from "#lib/format.js";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  const PAGE = 200;
  // svelte-ignore state_referenced_locally
  let entries = $state.raw(data.entries);
  // svelte-ignore state_referenced_locally
  let more = $state(data.entries.length === PAGE);
  let result = $state("");
  let anchor = $state<AuditAnchor | null>(null);
  let dsarSubject = $state("");
  let dsar = $state<DsarExport | null>(null);
  let problem = $state<string | null>(null);

  const columns: DataGridColumn[] = [
    { id: "seq", header: "Number" },
    {
      id: "at_micros",
      header: "When",
      format: (v) => dateTime(Number(v) / 1000),
    },
    { id: "actor", header: "Who", format: (v) => auditActor(String(v)) },
    { id: "action", header: "Action" },
    { id: "subject", header: "Record" },
    {
      id: "detail",
      header: "Detail",
      format: auditDetail,
      sortable: false,
    },
  ];

  async function loadMore() {
    problem = null;
    try {
      const next = await api<AuditEntry[]>(
        `/audit?after=${entries.at(-1)?.seq ?? 0}`,
      );
      entries = [...entries, ...next];
      more = next.length === PAGE;
    } catch (e) {
      problem = messageOf(e);
    }
  }

  async function verify() {
    problem = null;
    result = "Checking.";
    try {
      const v = await api<Verification>("/audit/verify");
      result = v.intact
        ? `The chain is intact: ${v.entries} entries checked.`
        : `The chain is broken at entry ${v.first_bad_seq}.`;
    } catch (e) {
      result = "";
      problem = messageOf(e);
    }
  }

  async function fetchAnchor() {
    problem = null;
    try {
      anchor = await api<AuditAnchor>("/audit/anchor");
    } catch (e) {
      problem = messageOf(e);
    }
  }

  async function exportDsar(event: SubmitEvent) {
    event.preventDefault();
    const subject = dsarSubject.trim();
    if (!subject) return;
    problem = null;
    try {
      dsar = await api<DsarExport>(
        `/compliance/dsar/${encodeURIComponent(subject)}`,
      );
    } catch (e) {
      problem = messageOf(e);
    }
  }
</script>

<h1>Audit log</h1>
<ErrorNotice message={problem} />
<div class="row">
  <button type="button" class="button primary" onclick={verify}>
    Verify the chain
  </button>
  <button type="button" class="button" onclick={fetchAnchor}>
    Fetch tail anchor
  </button>
  <p role="status">{result}</p>
</div>
{#if anchor}
  <section class="card stack" aria-label="Audit tail anchor">
    <h2>Tail anchor checkpoint</h2>
    <p>
      Sequence <strong>{anchor.last_seq}</strong> ({anchor.entries} total entries),
      captured {dateTime(anchor.anchored_at)}.
    </p>
    <p><code>{tailHash(anchor.tail_hash)}</code></p>
  </section>
{/if}
<details class="card">
  <summary>Subject access export (DSAR)</summary>
  <div class="stack">
    <p class="muted">
      Exports visible cases and public comments for one subject. Restricted
      departments outside your membership are not searched. They are named,
      without saying whether they hold anything, so that each can run its own
      export. Every export is audited.
    </p>
    <form onsubmit={exportDsar} class="row">
      <label class="field">
        Subject id
        <input required bind:value={dsarSubject} placeholder="bob" />
      </label>
      <button type="submit" class="button">Run DSAR export</button>
    </form>
    {#if dsar}
      <p role="status">
        Exported {dsar.cases.length} visible case(s) for {dsar.subject}
        ({dsar.audit_events_count} audit events).
        {#if dsar.restricted_departments_omitted.length > 0}
          Restricted departments not searched:
          {dsar.restricted_departments_omitted.join(", ")}. The audit event
          count also leaves out what you may not read about them.
        {:else}
          No restricted department was left out.
        {/if}
      </p>
      <pre>{JSON.stringify(dsar, null, 2)}</pre>
    {/if}
  </div>
</details>
<DataTable
  label="Audit entries, oldest first"
  {columns}
  rows={entries}
  rowId={(r) => String(r.seq)}
  emptyText="No entries."
/>
{#if more}<button type="button" class="button" onclick={loadMore}>
    Load more entries
  </button>{/if}
