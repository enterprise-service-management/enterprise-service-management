<!-- "All of these must hold" rows, for steps, fields and routing rules. -->
<script lang="ts">
  import { emptyCondition, type ConditionDraft } from "#lib/builder.js";

  let {
    conditions = $bindable(),
    legend,
    fieldKeys = [],
    id,
  }: {
    conditions: ConditionDraft[];
    legend: string;
    fieldKeys?: string[];
    id: string;
  } = $props();
</script>

<fieldset>
  <legend>{legend}</legend>
  {#each conditions as condition, i (i)}
    <div class="row">
      <label class="field">
        Field key
        <input bind:value={condition.field} list="{id}-keys" />
      </label>
      <label class="field">
        Comparison
        <select bind:value={condition.op}>
          <option value="eq">equals</option>
          <option value="ne">does not equal</option>
          <option value="gt">is greater than</option>
          <option value="lt">is less than</option>
          <option value="contains">contains</option>
        </select>
      </label>
      {#if condition.op === "eq" || condition.op === "ne"}
        <label class="field">
          Value type
          <select bind:value={condition.type}>
            <option value="text">Text</option>
            <option value="number">Number</option>
            <option value="boolean">Yes or no</option>
          </select>
        </label>
      {/if}
      <label class="field">
        Value
        {#if condition.type === "boolean" && (condition.op === "eq" || condition.op === "ne")}
          <select bind:value={condition.value}>
            <option value="true">Yes</option>
            <option value="false">No</option>
          </select>
        {:else}
          <input bind:value={condition.value} />
        {/if}
      </label>
      <button
        type="button"
        class="button"
        onclick={() => conditions.splice(i, 1)}
      >
        Remove condition {i + 1}
      </button>
    </div>
  {/each}
  <datalist id="{id}-keys">
    {#each fieldKeys as key (key)}<option value={key}></option>{/each}
  </datalist>
  <button
    type="button"
    class="button"
    onclick={() => conditions.push(emptyCondition())}
  >
    Add condition
  </button>
</fieldset>
