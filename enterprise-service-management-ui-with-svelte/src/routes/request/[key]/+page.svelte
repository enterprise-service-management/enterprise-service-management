<script lang="ts">
  import { goto } from "$app/navigation";
  import { ErrorSummary } from "@lilydesignsystem/svelte-headless";
  import { api, ApiError, messageOf, submissionKeys } from "#lib/api/client.js";
  import {
    evaluate,
    fieldProblems,
    initialValues,
    type Values,
  } from "#lib/form-view.js";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  // svelte-ignore state_referenced_locally
  let subject = $state(data.prefill.subject);
  // svelte-ignore state_referenced_locally
  let description = $state(data.prefill.description);
  // svelte-ignore state_referenced_locally
  let values = $state<Values>(initialValues(data.item.form));
  let byField = $state<Record<string, string>>({});
  let other = $state<string[]>([]);
  let busy = $state(false);
  const keys = submissionKeys();

  const shown = $derived(evaluate(data.item.form, values));

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    busy = true;
    byField = {};
    other = [];
    try {
      const body = {
        catalogue_key: data.item.key,
        subject,
        description,
        form: shown.data,
      };
      const made = await api<{ id: string }>("/requests", {
        method: "POST",
        body,
        idempotencyKey: keys.forBody("/requests", body),
      });
      await goto(`/cases/${made.id}`);
      keys.finish("/requests");
    } catch (e) {
      if (e instanceof ApiError && e.status === 422) {
        ({ byField, other } = fieldProblems(e.message, data.item.form));
      } else {
        other = [messageOf(e)];
      }
    } finally {
      busy = false;
    }
  }

  const labelOf = (key: string) =>
    data.item.form.find((f) => f.key === key)?.label ?? key;
</script>

<h1>{data.item.name}</h1>
<p>{data.item.description}</p>

{#if other.length > 0 || Object.keys(byField).length > 0}
  <ErrorSummary title="There is a problem" class="card">
    <ul>
      {#each Object.entries(byField) as [key, problem] (key)}
        <li><a href="#f-{key}">{labelOf(key)}: {problem}</a></li>
      {/each}
      {#each other as problem (problem)}<li>{problem}</li>{/each}
    </ul>
  </ErrorSummary>
{/if}

<!-- novalidate: the service says what is wrong, for every field at once. -->
<form onsubmit={submit} class="stack" novalidate>
  <label class="field">
    Summary (optional)
    <input bind:value={subject} maxlength="200" />
  </label>
  {#each shown.visible as field (field.key)}
    {const invalid = $derived(byField[field.key] !== undefined)}
    {const described = $derived(invalid ? `e-${field.key}` : undefined)}
    <div class="field">
      <label for="f-{field.key}">
        {field.label}{field.required ? " (required)" : ""}
      </label>
      {#if field.kind === "textarea"}
        <textarea
          id="f-{field.key}"
          rows="4"
          bind:value={values[field.key] as string}
          required={field.required}
          aria-invalid={invalid}
          aria-describedby={described}></textarea>
      {:else if field.kind === "boolean"}
        <input
          id="f-{field.key}"
          type="checkbox"
          bind:checked={values[field.key] as boolean}
          aria-invalid={invalid}
          aria-describedby={described}
        />
      {:else if field.kind === "select"}
        <select
          id="f-{field.key}"
          bind:value={values[field.key]}
          required={field.required}
          aria-invalid={invalid}
          aria-describedby={described}
        >
          <option value="">Choose one</option>
          {#each field.options ?? [] as option (option)}<option value={option}>
              {option}
            </option>{/each}
        </select>
      {:else}
        <!-- A number is held as text, so that what is sent is decided in one place. -->
        <input
          id="f-{field.key}"
          type={field.kind === "number" ? "text" : field.kind}
          inputmode={field.kind === "number" ? "decimal" : undefined}
          value={values[field.key] as string}
          oninput={(e) => (values[field.key] = e.currentTarget.value)}
          required={field.required}
          aria-invalid={invalid}
          aria-describedby={described}
        />
      {/if}
      {#if invalid}<p class="field-error" id="e-{field.key}">
          {byField[field.key]}
        </p>{/if}
    </div>
  {/each}
  <label class="field">
    Details (optional)
    <textarea rows="4" bind:value={description}></textarea>
  </label>
  <div>
    <button type="submit" class="button primary" disabled={busy}>
      Submit request
    </button>
  </div>
</form>
