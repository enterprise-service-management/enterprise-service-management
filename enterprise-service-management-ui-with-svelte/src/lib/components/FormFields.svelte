<!-- The inputs of a catalogue item's form. The caller decides which fields show. -->
<script lang="ts">
  import type { Field } from "#lib/api/types.js";
  import type { Values } from "#lib/form-view.js";

  let {
    fields,
    values = $bindable(),
    byField = {},
  }: {
    fields: Field[];
    values: Values;
    /** What the service said is wrong, by field key. */
    byField?: Record<string, string>;
  } = $props();
</script>

{#each fields as field (field.key)}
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
