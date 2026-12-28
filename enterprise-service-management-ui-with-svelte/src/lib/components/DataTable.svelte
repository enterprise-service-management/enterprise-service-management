<!-- This app's table: Lily's DataGrid as a plain, sortable HTML table. -->
<script lang="ts">
  import DataGrid from "@lilydesignsystem/svelte-data-grid";
  import type {
    DataGridColumn,
    DataGridRow,
  } from "@lilydesignsystem/svelte-data-grid";

  let {
    label,
    columns,
    rows,
    rowId,
    emptyText = "Nothing to show.",
  }: {
    label: string;
    columns: DataGridColumn[];
    rows: readonly object[];
    rowId: (row: DataGridRow) => string;
    emptyText?: string;
  } = $props();

  const cols = $derived(columns.map((c) => ({ sortable: true, ...c })));
</script>

<DataGrid
  {label}
  caption={label}
  columns={cols}
  rows={rows as DataGridRow[]}
  {rowId}
  mode="table"
  locale="en-GB"
  messages={{
    sortAnnouncement: (header: string, direction: string) =>
      `Sorted by ${header}, ${direction}`,
  }}
>
  {#snippet empty()}{emptyText}{/snippet}
</DataGrid>
