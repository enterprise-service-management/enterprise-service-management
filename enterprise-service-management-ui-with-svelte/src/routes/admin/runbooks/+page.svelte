<script lang="ts">
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  interface StepDraft {
    key: string;
    title: string;
    department: string;
    kind: "work" | "approval";
    depends_on: string;
    /** A number input binds a number, or null when it is empty. */
    due_hours: number | null;
  }

  let key = $state("");
  let title = $state("");
  let description = $state("");
  let department = $state("");
  let steps = $state<StepDraft[]>([
    {
      key: "check",
      title: "Verify prerequisites",
      department: "",
      kind: "work",
      depends_on: "",
      due_hours: null,
    },
  ]);
  let busy = $state(false);
  let problem = $state<string | null>(null);
  let saved = $state("");

  function addStep() {
    steps = [
      ...steps,
      {
        key: `step-${steps.length + 1}`,
        title: "",
        department,
        kind: "work",
        depends_on: "",
        due_hours: null,
      },
    ];
  }

  function removeStep(idx: number) {
    steps = steps.filter((_, i) => i !== idx);
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    saved = "";
    try {
      await api("/runbooks", {
        method: "POST",
        body: {
          key: key.trim(),
          title: title.trim(),
          description: description.trim(),
          department,
          steps: steps.map((s) => ({
            key: s.key.trim(),
            title: s.title.trim(),
            department: s.department || department,
            kind: s.kind,
            depends_on: s.depends_on
              .split(",")
              .map((d) => d.trim())
              .filter(Boolean),
            due_hours: s.due_hours ?? null,
          })),
        },
      });
      saved = `Saved runbook "${key.trim()}".`;
      key = "";
      title = "";
      description = "";
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function remove(id: string, rbKey: string) {
    busy = true;
    problem = null;
    saved = "";
    try {
      await api(`/runbooks/${id}`, { method: "DELETE" });
      saved = `Deleted runbook "${rbKey}".`;
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }
</script>

<h1>Operational runbooks</h1>
<p>
  Reusable checklist and approval step templates that agents can attach to
  active incidents, changes, or Post-Incident Reviews.
</p>
<ErrorNotice message={problem} />
{#if saved}<p role="status">{saved}</p>{/if}

<div class="table-scroll">
  <table>
    <caption>Registered runbooks</caption>
    <thead>
      <tr>
        <th scope="col">Key</th>
        <th scope="col">Title</th>
        <th scope="col">Department</th>
        <th scope="col">Steps</th>
        <th scope="col">Action</th>
      </tr>
    </thead>
    <tbody>
      {#each data.runbooks as rb (rb.id)}
        <tr>
          <th scope="row">{rb.key}</th>
          <td>{rb.title}</td>
          <td>{rb.department}</td>
          <td>{rb.steps.length}</td>
          <td>
            <button
              type="button"
              class="button"
              disabled={busy}
              aria-label="Delete runbook {rb.key}"
              onclick={() => remove(rb.id, rb.key)}
            >
              Delete
            </button>
          </td>
        </tr>
      {:else}
        <tr><td colspan="5">No runbooks yet.</td></tr>
      {/each}
    </tbody>
  </table>
</div>

<h2>Save a runbook</h2>
<form onsubmit={save} class="stack">
  <div class="row">
    <label class="field">
      Runbook key (lowercase slug)
      <input
        required
        maxlength="64"
        bind:value={key}
        placeholder="db-failover"
      />
    </label>
    <label class="field">
      Runbook title
      <input required maxlength="200" bind:value={title} />
    </label>
    <label class="field">
      Owning department
      <select required bind:value={department}>
        <option value="">Choose one</option>
        {#each data.departments as d (d.key)}
          <option value={d.key}>{d.name}</option>
        {/each}
      </select>
    </label>
  </div>
  <label class="field">
    Description (optional)
    <input maxlength="1000" bind:value={description} />
  </label>

  <h3>Checklist steps</h3>
  {#each steps as step, i (i)}
    <fieldset class="card stack">
      <legend>Step {i + 1}</legend>
      <div class="row">
        <label class="field">
          Step key
          <input required bind:value={step.key} />
        </label>
        <label class="field">
          Step title
          <input required bind:value={step.title} />
        </label>
        <label class="field">
          Kind
          <select bind:value={step.kind}>
            <option value="work">Work</option>
            <option value="approval">Approval</option>
          </select>
        </label>
        <label class="field">
          Depends on (comma-separated keys)
          <input bind:value={step.depends_on} />
        </label>
        <label class="field">
          Due hours (optional)
          <input type="number" min="1" bind:value={step.due_hours} />
        </label>
      </div>
      {#if steps.length > 1}
        <div>
          <button type="button" class="button" onclick={() => removeStep(i)}>
            Remove step
          </button>
        </div>
      {/if}
    </fieldset>
  {/each}

  <div class="row">
    <button type="button" class="button" onclick={addStep}>Add step</button>
    <button type="submit" class="button primary" disabled={busy}>
      Save runbook
    </button>
  </div>
</form>
