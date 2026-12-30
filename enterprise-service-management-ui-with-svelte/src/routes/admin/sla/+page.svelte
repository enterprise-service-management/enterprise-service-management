<script lang="ts">
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import { policyBody, type PolicyDraft } from "#lib/builder.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import { duration, words } from "#lib/format.js";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  let policy = $state<PolicyDraft>({
    department: "",
    priority: "normal",
    response_minutes: 60,
    resolve_minutes: 480,
    warn_percent: 80,
    working_hours: false,
    holidays: "",
    time_zone: "Europe/London",
    start_hour: 9,
    end_hour: 17,
  });
  let problem = $state<string | null>(null);
  let saved = $state("");
  let olaDepartment = $state("");
  let olaPriority = $state("normal");
  let olaMinutes = $state(120);
  let olaSaved = $state("");
  let defPriority = $state("normal");
  let defResponse = $state(120);
  let defResolve = $state(960);
  let defWarn = $state(80);
  let defSaved = $state("");

  async function saveDefaultSla(event: SubmitEvent) {
    event.preventDefault();
    problem = null;
    defSaved = "";
    try {
      await api("/sla-policies/defaults", {
        method: "PUT",
        body: {
          priority: defPriority,
          response_minutes: Number(defResponse),
          resolve_minutes: Number(defResolve),
          warn_percent: Number(defWarn),
          calendar: null,
        },
      });
      defSaved = "Fallback default SLA saved.";
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    }
  }

  async function saveOla(event: SubmitEvent) {
    event.preventDefault();
    problem = null;
    olaSaved = "";
    try {
      await api("/ola-policies", {
        method: "PUT",
        body: {
          department: olaDepartment,
          priority: olaPriority,
          target_minutes: Number(olaMinutes),
          calendar: null,
        },
      });
      olaSaved = "OLA target saved.";
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    }
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    problem = null;
    saved = "";
    try {
      await api("/sla-policies", {
        method: "PUT",
        body: policyBody($state.snapshot(policy)),
      });
      saved = "Policy saved.";
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    }
  }
</script>

<h1>Service level (SLA) policies</h1>
<div class="table-scroll">
  <table>
    <caption>Targets by department and priority</caption>
    <thead>
      <tr>
        <th scope="col">Department</th><th scope="col">Priority</th><th
          scope="col"
        >
          Respond within
        </th>
        <th scope="col">Resolve within</th><th scope="col">Warn at</th><th
          scope="col"
        >
          Clock
        </th>
      </tr>
    </thead>
    <tbody>
      {#each data.policies as p (`${p.department}/${p.priority}`)}
        <tr>
          <th scope="row">{p.department}</th>
          <td>{words(p.priority)}</td>
          <td>{duration(p.response_minutes * 60)}</td>
          <td>{duration(p.resolve_minutes * 60)}</td>
          <td>{p.warn_percent}%</td>
          <td>
            {p.calendar
              ? `${p.calendar.start_hour}:00 to ${p.calendar.end_hour}:00, Monday to Friday, ${p.calendar.time_zone}`
              : "All hours"}
            {#if p.calendar?.holidays?.length}
              <p>Excluding {p.calendar.holidays.join(", ")}</p>
            {/if}
          </td>
        </tr>
      {:else}
        <tr><td colspan="6">No policies yet.</td></tr>
      {/each}
    </tbody>
  </table>
</div>

<h2>Set a policy</h2>
<ErrorNotice message={problem} />
<p role="status">{saved}</p>
<form onsubmit={save} class="stack">
  <label class="field">
    Department
    <select required bind:value={policy.department}>
      <option value="">Choose one</option>
      {#each data.departments as d (d.key)}<option value={d.key}>
          {d.name}
        </option>{/each}
    </select>
  </label>
  <label class="field">
    Priority
    <select bind:value={policy.priority}>
      {#each ["low", "normal", "high", "urgent"] as p (p)}<option value={p}>
          {words(p)}
        </option>{/each}
    </select>
  </label>
  <label class="field">
    Response minutes <input
      type="number"
      min="0"
      required
      bind:value={policy.response_minutes}
    />
  </label>
  <label class="field">
    Resolution minutes <input
      type="number"
      min="0"
      required
      bind:value={policy.resolve_minutes}
    />
  </label>
  <label class="field">
    Warn at percent of time <input
      type="number"
      min="0"
      max="100"
      required
      bind:value={policy.warn_percent}
    />
  </label>
  <label>
    <input type="checkbox" bind:checked={policy.working_hours} /> Count working hours
    only
  </label>
  {#if policy.working_hours}
    <div class="row">
      <label class="field">
        Time zone <input required bind:value={policy.time_zone} />
      </label>
      <label class="field">
        Start hour <input
          type="number"
          min="0"
          max="23"
          required
          bind:value={policy.start_hour}
        />
      </label>
      <label class="field">
        End hour <input
          type="number"
          min="1"
          max="23"
          required
          bind:value={policy.end_hour}
        />
      </label>
    </div>
    <label class="field">
      Public holidays (optional, one YYYY-MM-DD date per line)
      <textarea rows="4" bind:value={policy.holidays}></textarea>
    </label>
    <p>Saving replaces all holiday dates for this department and priority.</p>
  {/if}
  <div><button type="submit" class="button primary">Save policy</button></div>
</form>

<h2>Fallback default SLAs</h2>
<p>
  Applied automatically when a case's department and priority have no explicit
  SLA policy, so no case slips through without targets.
</p>
<div class="table-scroll">
  <table>
    <caption>Tenant fallback default SLA policies</caption>
    <thead>
      <tr>
        <th scope="col">Priority</th>
        <th scope="col">Respond within</th>
        <th scope="col">Resolve within</th>
        <th scope="col">Warn at</th>
      </tr>
    </thead>
    <tbody>
      {#each data.defaults as d (d.priority)}
        <tr>
          <th scope="row">{words(d.priority)}</th>
          <td>{duration(d.response_minutes * 60)}</td>
          <td>{duration(d.resolve_minutes * 60)}</td>
          <td>{d.warn_percent}%</td>
        </tr>
      {:else}
        <tr><td colspan="4">No fallback default SLAs yet.</td></tr>
      {/each}
    </tbody>
  </table>
</div>
{#if defSaved}<p role="status">{defSaved}</p>{/if}
<form onsubmit={saveDefaultSla} class="row">
  <label class="field">
    Default priority
    <select bind:value={defPriority}>
      {#each ["low", "normal", "high", "urgent"] as p (p)}
        <option value={p}>{words(p)}</option>
      {/each}
    </select>
  </label>
  <label class="field">
    Default response minutes
    <input type="number" min="1" required bind:value={defResponse} />
  </label>
  <label class="field">
    Default resolution minutes
    <input type="number" min="1" required bind:value={defResolve} />
  </label>
  <label class="field">
    Default warn percent
    <input type="number" min="1" max="100" required bind:value={defWarn} />
  </label>
  <button type="submit" class="button">Save default SLA</button>
</form>

<h2>Operational Level Agreements (OLAs)</h2>
<p>Internal task handoff targets per executing department and case priority.</p>
<div class="table-scroll">
  <table>
    <caption>Internal OLA task targets</caption>
    <thead>
      <tr>
        <th scope="col">Task department</th>
        <th scope="col">Priority</th>
        <th scope="col">Target duration</th>
      </tr>
    </thead>
    <tbody>
      {#each data.olas as o (`${o.department}/${o.priority}`)}
        <tr>
          <th scope="row">{o.department}</th>
          <td>{words(o.priority)}</td>
          <td>{duration(o.target_minutes * 60)}</td>
        </tr>
      {:else}
        <tr><td colspan="3">No OLA targets yet.</td></tr>
      {/each}
    </tbody>
  </table>
</div>
{#if olaSaved}<p role="status">{olaSaved}</p>{/if}
<form onsubmit={saveOla} class="row">
  <label class="field">
    OLA department
    <select required bind:value={olaDepartment}>
      <option value="">Choose one</option>
      {#each data.departments as d (d.key)}
        <option value={d.key}>{d.name}</option>
      {/each}
    </select>
  </label>
  <label class="field">
    OLA priority
    <select bind:value={olaPriority}>
      {#each ["low", "normal", "high", "urgent"] as p (p)}
        <option value={p}>{words(p)}</option>
      {/each}
    </select>
  </label>
  <label class="field">
    Target minutes
    <input type="number" min="1" required bind:value={olaMinutes} />
  </label>
  <button type="submit" class="button">Save OLA target</button>
</form>
