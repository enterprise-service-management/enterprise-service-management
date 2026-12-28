<script lang="ts">
  import Pages from "#lib/components/Pages.svelte";
  import { dateTime, words } from "#lib/format.js";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();
</script>

<h1>Tasks</h1>
<p><a href="/tasks/cover">Manage approval cover</a></p>
{#if data.tasks.rows.length === 0}
  <p>No tasks are ready for your departments.</p>
{:else}
  <div class="table-scroll">
    <table>
      <caption>Ready tasks of your departments, earliest due first</caption>
      <thead>
        <tr>
          <th scope="col">Task</th><th scope="col">Case</th><th scope="col">
            Type
          </th>
          <th scope="col">Department</th><th scope="col">Due</th>
        </tr>
      </thead>
      <tbody>
        {#each data.tasks.rows as task (`${task.case_id}/${task.key}`)}
          <tr>
            <th scope="row">{task.title}</th>
            <td><a href="/cases/{task.case_id}">Case {task.case_number}</a></td>
            <td>
              {words(task.kind)}
              {#if task.approver}
                {task.approver === data.me?.sub
                  ? "assigned to you"
                  : `on behalf of ${task.approver}`}
              {/if}
            </td>
            <td>{task.department}</td>
            <td>{task.paused ? "Paused" : dateTime(task.due_at)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}
<Pages
  name="tasks"
  path="/tasks"
  page={data.tasks.page}
  more={data.tasks.more}
/>
