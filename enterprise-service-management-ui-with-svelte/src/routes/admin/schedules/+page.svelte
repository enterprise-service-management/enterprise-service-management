<script lang="ts">
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import type { ScheduledRequest } from "#lib/api/types.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import FormFields from "#lib/components/FormFields.svelte";
  import {
    evaluate,
    fieldProblems,
    initialValues,
    type Values,
  } from "#lib/form-view.js";
  import { dateTime } from "#lib/format.js";
  import { scheduleState } from "#lib/schedules.js";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  let catalogueKey = $state("");
  let subject = $state("");
  let description = $state("");
  let requester = $state("");
  let intervalDays = $state("30");
  let nextRunAt = $state("2027-01-15T09:00:00Z");
  let problem = $state<string | null>(null);
  let notice = $state("");
  let busy = $state(false);
  /** The answers to the chosen item's form, sent with each case it opens. */
  let values = $state<Values>({});
  let byField = $state<Record<string, string>>({});

  const fields = $derived(
    data.catalogue.find((item) => item.key === catalogueKey)?.form ?? [],
  );
  const shown = $derived(evaluate(fields, values));

  function choose(key: string) {
    catalogueKey = key;
    values = initialValues(fields);
    byField = {};
  }

  async function addSchedule(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    notice = "";
    byField = {};
    const days = intervalDays.trim() ? Number(intervalDays) : null;
    try {
      await api("/schedules", {
        method: "POST",
        body: {
          catalogue_key: catalogueKey,
          subject: subject.trim(),
          description: description.trim(),
          form: shown.data,
          requester: requester.trim(),
          interval_days: days,
          next_run_at: nextRunAt.trim(),
        },
      });
      notice = `Scheduled "${subject.trim()}".`;
      subject = description = "";
      values = initialValues(fields);
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
      byField = fieldProblems(problem, fields).byField;
    } finally {
      busy = false;
    }
  }

  async function runDue() {
    busy = true;
    problem = null;
    notice = "";
    try {
      const res = await api<{ triggered: number; failed: number }>(
        "/schedules/run",
        { method: "POST" },
      );
      notice = `Opened ${res.triggered} scheduled case(s).`;
      if (res.failed > 0) {
        problem = `${res.failed} schedule(s) could not open a case. One the service refuses is switched off; one that stays active is tried again.`;
      }
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function remove(item: ScheduledRequest) {
    if (!confirm(`Delete schedule "${item.subject}"?`)) return;
    busy = true;
    problem = null;
    notice = "";
    try {
      await api(`/schedules/${item.id}`, { method: "DELETE" });
      notice = `Deleted schedule "${item.subject}".`;
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }
</script>

<h1>Scheduled requests & expiry triggers</h1>
<p>
  Recurring service requests and one-off expiry reminders (contracts, licences,
  right-to-work checks). Leave interval blank for a one-off trigger.
</p>
<ErrorNotice message={problem} />
{#if notice}<p role="status">{notice}</p>{/if}

<div class="row">
  <button type="button" class="button" disabled={busy} onclick={runDue}>
    Run due schedules now
  </button>
</div>

{#if data.schedules.length > 0}
  <table class="card">
    <thead>
      <tr>
        <th scope="col">Subject</th>
        <th scope="col">Catalogue item</th>
        <th scope="col">Requester</th>
        <th scope="col">Cadence</th>
        <th scope="col">Next run</th>
        <th scope="col">State</th>
        <th scope="col">Actions</th>
      </tr>
    </thead>
    <tbody>
      {#each data.schedules as item (item.id)}
        <tr>
          <th scope="row">{item.subject}</th>
          <td>{item.catalogue_key}</td>
          <td>{item.requester}</td>
          <td>
            {item.interval_days
              ? `Every ${item.interval_days} days`
              : "One-off"}
          </td>
          <td>{item.active ? dateTime(item.next_run_at) : "None"}</td>
          <td>{scheduleState(item)}</td>
          <td>
            <button
              type="button"
              class="button"
              disabled={busy}
              aria-label="Delete {item.subject}"
              onclick={() => remove(item)}
            >
              Delete
            </button>
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
  {#if data.schedules.some((item) => scheduleState(item) === "Switched off")}
    <p>
      The service switches off a schedule it cannot open a case for, and the
      audit log records why (<code>schedule.failed</code>). Once the cause is
      fixed, delete the schedule and add it again.
    </p>
  {/if}
{:else}
  <p>No scheduled requests configured yet.</p>
{/if}

<h2>Add a scheduled request</h2>
<form onsubmit={addSchedule} class="stack card">
  <div class="row">
    <label class="field">
      Catalogue item
      <select required bind:value={() => catalogueKey, choose}>
        <option value="">Choose one</option>
        {#each data.catalogue as item (item.key)}
          <option value={item.key}>{item.name} ({item.key})</option>
        {/each}
      </select>
    </label>
    <label class="field">
      Requester id
      <input required bind:value={requester} placeholder="ada" />
    </label>
  </div>
  <label class="field">
    Subject
    <input required maxlength="200" bind:value={subject} />
  </label>
  <label class="field">
    Description (optional)
    <textarea rows="3" bind:value={description}></textarea>
  </label>
  <FormFields fields={shown.visible} bind:values {byField} />
  <div class="row">
    <label class="field">
      Interval in days (blank = one-off expiry)
      <input
        inputmode="numeric"
        value={intervalDays}
        oninput={(e) => (intervalDays = e.currentTarget.value)}
      />
    </label>
    <label class="field">
      Next run (RFC 3339 UTC)
      <input required bind:value={nextRunAt} />
    </label>
  </div>
  <div>
    <button type="submit" class="button primary" disabled={busy}>
      Add schedule
    </button>
  </div>
</form>
