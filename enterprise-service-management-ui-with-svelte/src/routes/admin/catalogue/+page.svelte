<script lang="ts">
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import type { CatalogueItem } from "#lib/api/types.js";
  import { emptyField, emptyItem, emptyRule, itemBody } from "#lib/builder.js";
  import { itemDraft } from "#lib/builder-item.js";
  import ConditionsEditor from "#lib/components/ConditionsEditor.svelte";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import { words } from "#lib/format.js";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  let item = $state(emptyItem());
  let problem = $state<string | null>(null);
  let saved = $state("");
  let busy = $state(false);

  const fieldKeys = $derived(item.form.map((f) => f.key).filter(Boolean));
  const workflows = $derived([...new Set(data.workflows.map((w) => w.key))]);
  const priorities = ["low", "normal", "high", "urgent"];

  function canDelete(existing: CatalogueItem): boolean {
    const dept = data.departments.find((d) => d.key === existing.department);
    return (
      !dept?.restricted ||
      Boolean(data.me?.departments.includes(existing.department))
    );
  }

  function edit(existing: CatalogueItem) {
    item = itemDraft(existing);
    saved = "";
    problem = null;
  }

  async function remove(existing: CatalogueItem) {
    if (
      !confirm(
        `Delete "${existing.name}"? Only unused catalogue items can be deleted.`,
      )
    )
      return;
    busy = true;
    problem = null;
    saved = "";
    try {
      await api(`/catalogue/${encodeURIComponent(existing.key)}`, {
        method: "DELETE",
      });
      if (item.key === existing.key) item = emptyItem();
      saved = `Deleted ${existing.name}.`;
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    saved = "";
    try {
      const body = itemBody($state.snapshot(item));
      await api("/catalogue", { method: "POST", body });
      saved = `Saved ${body.name}.`;
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }
</script>

<h1>Catalogue items</h1>
<ul>
  {#each data.items as existing (existing.key)}
    <li>
      {existing.name} ({existing.department_name}){existing.active
        ? ""
        : ", inactive"}
      {#if existing.translation_stale}
        <span class="pill warn">Translation stale</span>
      {/if}
      <button
        type="button"
        class="button"
        disabled={busy}
        onclick={() => edit(existing)}
      >
        Edit {existing.name}
      </button>
      {#if canDelete(existing)}
        <button
          type="button"
          class="button"
          disabled={busy}
          onclick={() => remove(existing)}
        >
          Delete {existing.name}
        </button>
      {/if}
    </li>
  {:else}
    <li>No items yet.</li>
  {/each}
</ul>
<button type="button" class="button" onclick={() => (item = emptyItem())}>
  Start a new item
</button>

<h2>Item</h2>
<p>
  Saving with an existing key replaces that item. An inactive item cannot be
  requested; tick Active and save to offer it again.
</p>
<ErrorNotice message={problem} />
<p role="status">{saved}</p>
<div class="split-pane">
  <form onsubmit={save}>
    <div class="row">
      <label class="field">
        Item key <input required bind:value={item.key} />
      </label>
      <label class="field">
        Item name <input required bind:value={item.name} />
      </label>
      <label class="field">
        Department
        <select required bind:value={item.department}>
          <option value="">Choose one</option>
          {#each data.departments as d (d.key)}<option value={d.key}>
              {d.name}
            </option>{/each}
        </select>
      </label>
      <label class="field">Kind <input bind:value={item.kind} /></label>
      <label class="field">
        Workflow
        <select bind:value={item.workflow_key}>
          <option value="">None</option>
          {#each workflows as key (key)}<option value={key}>
              {key}
            </option>{/each}
        </select>
      </label>
      <label class="field">
        Priority
        <select bind:value={item.priority}>
          {#each priorities as p (p)}<option value={p}>
              {words(p)}
            </option>{/each}
        </select>
      </label>
    </div>
    <label class="field">
      Description <textarea rows="2" bind:value={item.description}></textarea>
    </label>
    <div class="row">
      <label class="field">
        Secondary language name
        <input
          bind:value={item.secondary_name}
          placeholder="Optional second official language"
        />
      </label>
    </div>
    <label class="field">
      Secondary language description
      <textarea
        rows="2"
        bind:value={item.secondary_description}
        placeholder="Optional translation shown alongside primary text"
      ></textarea>
    </label>
    <label><input type="checkbox" bind:checked={item.active} /> Active</label>

    <h3>Request form</h3>
    {#each item.form as field, i (i)}
      <fieldset class="card">
        <legend>Field {i + 1}</legend>
        <div class="row">
          <label class="field">
            Field key <input required bind:value={field.key} />
          </label>
          <label class="field">
            Label <input required bind:value={field.label} />
          </label>
          <label class="field">
            Field type
            <select bind:value={field.kind}>
              <option value="text">One line of text</option>
              <option value="textarea">Several lines of text</option>
              <option value="number">Number</option>
              <option value="date">Date</option>
              <option value="boolean">Yes or no</option>
              <option value="select">Choice from a list</option>
              <option value="email">Email address</option>
            </select>
          </label>
          <label>
            <input type="checkbox" bind:checked={field.required} /> Required
          </label>
        </div>
        {#if field.kind === "select"}
          <label class="field">
            Choices, one per line <textarea
              rows="3"
              required
              bind:value={field.options}></textarea>
          </label>
        {/if}
        <ConditionsEditor
          bind:conditions={field.when}
          legend="Ask only when"
          {fieldKeys}
          id="field-{i}"
        />
        <button
          type="button"
          class="button"
          onclick={() => item.form.splice(i, 1)}
        >
          Remove field {i + 1}
        </button>
      </fieldset>
    {/each}
    <button
      type="button"
      class="button"
      onclick={() => item.form.push(emptyField())}
    >
      Add field
    </button>

    <h3>Routing rules</h3>
    <p>The first rule whose conditions all hold wins.</p>
    {#each item.routing as rule, i (i)}
      <fieldset class="card">
        <legend>Rule {i + 1}</legend>
        <ConditionsEditor
          bind:conditions={rule.when}
          legend="When"
          {fieldKeys}
          id="rule-{i}"
        />
        <div class="row">
          <label class="field">Queue <input bind:value={rule.queue} /></label>
          <label class="field">
            Set priority
            <select bind:value={rule.priority}>
              <option value="">Leave as it is</option>
              {#each priorities as p (p)}<option value={p}>
                  {words(p)}
                </option>{/each}
            </select>
          </label>
          <button
            type="button"
            class="button"
            onclick={() => item.routing.splice(i, 1)}
          >
            Remove rule {i + 1}
          </button>
        </div>
      </fieldset>
    {/each}
    <div class="row">
      <button
        type="button"
        class="button"
        onclick={() => item.routing.push(emptyRule())}
      >
        Add routing rule
      </button>
      <button type="submit" class="button primary">Save item</button>
    </div>
  </form>
  <aside class="card stack" aria-label="Live form preview">
    <h3>Live form preview</h3>
    <p>
      <strong>{item.name || "Untitled service"}</strong>
      ({words(item.kind)}, {words(item.priority)} priority)
    </p>
    {#if item.description}<p class="muted">{item.description}</p>{/if}
    {#if item.secondary_name || item.secondary_description}
      <p>
        <strong>{item.secondary_name || "Secondary language"}</strong>
        {#if item.secondary_description}
          — <span class="muted">{item.secondary_description}</span>
        {/if}
      </p>
    {/if}
    {#each item.form as f, idx (idx)}
      <div class="field">
        <span>
          {f.label || f.key || `Field ${idx + 1}`}{f.required ? " *" : ""}
          <em class="muted">({words(f.kind)})</em>
        </span>
        {#if f.kind === "select" && f.options.trim()}
          <span class="muted">Options: {f.options}</span>
        {/if}
        {#if f.when.length > 0}
          <span class="muted">
            Shown conditionally ({f.when.length} rule(s))
          </span>
        {/if}
      </div>
    {:else}
      <p class="muted">No custom form fields yet.</p>
    {/each}
  </aside>
</div>
