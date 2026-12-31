<script lang="ts">
  import { goto } from "$app/navigation";
  import { ErrorSummary } from "@lilydesignsystem/svelte-headless";
  import { api, ApiError, messageOf, submissionKeys } from "#lib/api/client.js";
  import FormFields from "#lib/components/FormFields.svelte";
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
  <FormFields fields={shown.visible} bind:values {byField} />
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
