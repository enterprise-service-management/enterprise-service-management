<script lang="ts">
  import { duration, words } from "#lib/format.js";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();
</script>

<h1>Insight</h1>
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
