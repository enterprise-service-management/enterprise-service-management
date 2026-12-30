<script lang="ts">
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import type { Workflow } from "#lib/api/types.js";
  import { emptyStep, stepDraft, workflowBody } from "#lib/builder.js";
  import ConditionsEditor from "#lib/components/ConditionsEditor.svelte";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  let key = $state("");
  let name = $state("");
  let steps = $state([emptyStep()]);
  let problem = $state<string | null>(null);
  let saved = $state("");

  // The list is ordered newest version first within each key.
  const latest = $derived(
    data.workflows.filter(
      (w, i) => data.workflows.findIndex((o) => o.key === w.key) === i,
    ),
  );

  function edit(workflow: Workflow) {
    key = workflow.key;
    name = workflow.name;
    steps = workflow.steps.map(stepDraft);
    saved = "";
    problem = null;
  }

  async function publish(event: SubmitEvent) {
    event.preventDefault();
    problem = null;
    saved = "";
    try {
      const made = await api<{ key: string; version: number }>("/workflows", {
        method: "POST",
        body: workflowBody(key, name, $state.snapshot(steps)),
      });
      saved = `Published ${made.key} version ${made.version}.`;
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    }
  }
</script>

<h1>Workflow builder</h1>
{#if latest.length > 0}
  <h2>Published workflows</h2>
  <ul>
    {#each latest as w (w.key)}
      <li>
        {w.name} ({w.key}, version {w.version})
        <button type="button" class="button" onclick={() => edit(w)}>
          Edit {w.name}
        </button>
      </li>
    {/each}
  </ul>
{/if}

<h2>Workflow</h2>
<p>
  Publishing makes a new version. Open cases keep the steps they started with.
</p>
<ErrorNotice message={problem} />
<p role="status">{saved}</p>
<form onsubmit={publish}>
  <div class="row">
    <label class="field">
      Workflow key <input required bind:value={key} />
    </label>
    <label class="field">
      Workflow name <input required bind:value={name} />
    </label>
  </div>

  {#each steps as step, i (i)}
    <fieldset class="card">
      <legend>Step {i + 1}</legend>
      <div class="row">
        <label class="field">
          Step key <input required bind:value={step.key} />
        </label>
        <label class="field">
          Title <input required bind:value={step.title} />
        </label>
        <label class="field">
          Department
          <select required bind:value={step.department}>
            <option value="">Choose one</option>
            {#each data.departments as d (d.key)}<option value={d.key}>
                {d.name}
              </option>{/each}
          </select>
        </label>
        <label class="field">
          Type
          <select bind:value={step.kind}>
            <option value="work">Work</option>
            <option value="approval">Approval</option>
          </select>
        </label>
        {#if step.kind === "approval"}
          <label class="field">
            Approver id (optional)
            <input
              maxlength="200"
              bind:value={step.approver}
              placeholder="Any eligible agent"
            />
          </label>
          <label class="field">
            Approver pool (comma-separated, optional)
            <input
              bind:value={step.approvers}
              placeholder="fiona, felix, frank"
            />
          </label>
          <label class="field">
            Quorum count (optional)
            <input
              inputmode="numeric"
              value={step.quorum}
              placeholder="1"
              oninput={(e) => (step.quorum = e.currentTarget.value)}
            />
          </label>
        {/if}
        <label class="field">
          Due hours after ready
          <input
            inputmode="numeric"
            value={step.due_hours}
            oninput={(e) => (step.due_hours = e.currentTarget.value)}
          />
        </label>
      </div>
      {#if steps.length > 1}
        <fieldset>
          <legend>Starts after</legend>
          {#each steps as other, j (j)}
            {#if j !== i && other.key.trim()}
              <label>
                <input
                  type="checkbox"
                  value={other.key.trim()}
                  bind:group={step.depends_on}
                />
                {other.title || other.key}
              </label>
            {/if}
          {/each}
        </fieldset>
      {/if}
      <ConditionsEditor
        bind:conditions={step.when}
        legend="Only when (request form answers)"
        id="step-{i}"
      />
      <button type="button" class="button" onclick={() => steps.splice(i, 1)}>
        Remove step {i + 1}
      </button>
    </fieldset>
  {/each}

  <div class="row">
    <button
      type="button"
      class="button"
      onclick={() => steps.push(emptyStep())}
    >
      Add step
    </button>
    <button type="submit" class="button primary">Publish workflow</button>
  </div>
</form>
