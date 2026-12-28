<script lang="ts">
  import type { DataGridColumn } from "@lilydesignsystem/svelte-data-grid";
  import { api, messageOf } from "#lib/api/client.js";
  import type { AuditEntry, Verification } from "#lib/api/types.js";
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
  let problem = $state<string | null>(null);

  const columns: DataGridColumn[] = [
    { id: "seq", header: "Number" },
    {
      id: "at_micros",
      header: "When",
      format: (v) => dateTime(Number(v) / 1000),
    },
    { id: "actor", header: "Who" },
    { id: "action", header: "Action" },
    { id: "subject", header: "Record" },
    {
      id: "detail",
      header: "Detail",
      format: (v) => JSON.stringify(v),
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
</script>

<h1>Audit log</h1>
<ErrorNotice message={problem} />
<div class="row">
  <button type="button" class="button primary" onclick={verify}>
    Verify the chain
  </button>
  <p role="status">{result}</p>
</div>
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
