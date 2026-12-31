<script lang="ts">
  import { duration, words } from "#lib/format.js";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();
</script>

<h1>Insight</h1>
<nav aria-label="Insight range and export" class="action-bar">
  {#each ["30", "90", "365"] as d (d)}
    <a
      class={["pill-action", data.days === d && "pill-active"]}
      aria-current={data.days === d ? "page" : undefined}
      href="/insight?days={d}"
    >
      Last {d} days
    </a>
  {/each}
  <a class="pill-action" href="/api/proxy/api/analytics/export?format=csv">
    Export CSV
  </a>
  <a class="pill-action" href="/api/proxy/api/analytics/export?format=json">
    Export JSON
  </a>
</nav>
<div class="table-scroll">
  <table>
    <caption>Cases by department</caption>
    <thead>
      <tr>
        <th scope="col">Department</th><th scope="col">Total</th><th
          scope="col"
        >
          Open
        </th>
        <th scope="col">With targets</th><th scope="col">Breached</th>
        <th scope="col">Median time to resolve</th><th scope="col">
          90th percentile time to resolve
        </th><th scope="col">Satisfaction</th>
      </tr>
    </thead>
    <tbody>
      {#each data.summary.departments as d (d.department)}
        <tr>
          <th scope="row">{d.department}</th>
          <td>{d.total}</td><td>{d.open}</td><td>{d.with_targets}</td><td>
            {d.breached}
          </td>
          <td>{duration(d.median_resolve_seconds)}</td><td>
            {duration(d.p90_resolve_seconds)}
          </td>
          <td>
            {d.satisfaction_average != null && d.satisfaction_responses != null
              ? `${d.satisfaction_average.toFixed(1)} / 5 (${d.satisfaction_responses})`
              : "—"}
          </td>
        </tr>
      {:else}
        <tr><td colspan="8">No cases to report.</td></tr>
      {/each}
    </tbody>
  </table>
</div>
<p>
  Satisfaction averages are shown only for departments with at least 5
  responses.
</p>

<h2>Assistant</h2>
<p>
  Asked {data.summary.assistant.asked} times. Helped: {data.summary.assistant
    .helped}. Did not help:
  {data.summary.assistant.not_helped}.
</p>

<h2>Process bottlenecks</h2>
<div class="table-scroll">
  <table>
    <caption>Status changes, longest typical wait first</caption>
    <thead>
      <tr>
        <th scope="col">From</th><th scope="col">To</th><th scope="col">
          Times
        </th>
        <th scope="col">Median wait</th>
      </tr>
    </thead>
    <tbody>
      {#each data.process as edge (`${edge.from}>${edge.to}`)}
        <tr>
          <th scope="row">{words(edge.from)}</th>
          <td>{words(edge.to)}</td><td>{edge.count}</td><td>
            {duration(edge.median_seconds)}
          </td>
        </tr>
      {:else}
        <tr><td colspan="4">No status changes yet.</td></tr>
      {/each}
    </tbody>
  </table>
</div>

<h2>Volume &amp; SLA trends (last {data.trends.days} days)</h2>
<div class="table-scroll">
  <table>
    <caption>Weekly case volume and SLA breaches</caption>
    <thead>
      <tr>
        <th scope="col">Period</th>
        <th scope="col">Opened</th>
        <th scope="col">Resolved</th>
        <th scope="col">Breached</th>
      </tr>
    </thead>
    <tbody>
      {#each data.trends.series as row (row.period)}
        <tr>
          <th scope="row">{row.period}</th>
          <td>{row.opened}</td>
          <td>{row.resolved}</td>
          <td>{row.breached}</td>
        </tr>
      {:else}
        <tr><td colspan="4">No cases in this period.</td></tr>
      {/each}
    </tbody>
  </table>
</div>

<h2>Cross-department task handoffs</h2>
<div class="table-scroll">
  <table>
    <caption>Completed tasks by executing department</caption>
    <thead>
      <tr>
        <th scope="col">Task department</th>
        <th scope="col">Completed tasks</th>
        <th scope="col">Median completion time</th>
      </tr>
    </thead>
    <tbody>
      {#each data.trends.handoffs as h (h.department)}
        <tr>
          <th scope="row">{h.department}</th>
          <td>{h.tasks_completed}</td>
          <td>{duration(h.median_seconds)}</td>
        </tr>
      {:else}
        <tr><td colspan="3">No completed tasks in this period.</td></tr>
      {/each}
    </tbody>
  </table>
</div>

<h2>Language parity</h2>
<div class="table-scroll">
  <table>
    <caption>
      Response and resolution parity by language (suppressed below 5 cases)
    </caption>
    <thead>
      <tr>
        <th scope="col">Language</th>
        <th scope="col">Cases</th>
        <th scope="col">Breached</th>
        <th scope="col">Median first response</th>
        <th scope="col">Median resolve</th>
      </tr>
    </thead>
    <tbody>
      {#each data.parity.languages as row (row.language)}
        <tr>
          <th scope="row">{row.language}</th>
          {#if row.suppressed}
            <td colspan="4">Suppressed (fewer than 5 cases)</td>
          {:else}
            <td>{row.total}</td>
            <td>{row.breached}</td>
            <td>{duration(row.median_response_seconds)}</td>
            <td>{duration(row.median_resolve_seconds)}</td>
          {/if}
        </tr>
      {:else}
        <tr><td colspan="5">No language data yet.</td></tr>
      {/each}
    </tbody>
  </table>
</div>
