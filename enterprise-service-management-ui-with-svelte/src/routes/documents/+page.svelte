<script lang="ts">
  import { api, messageOf } from "#lib/api/client.js";
  import type { Found } from "#lib/api/types.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import { words } from "#lib/format.js";

  let text = $state("");
  let fields = $state<Found[] | null>(null);
  let problem = $state<string | null>(null);

  async function extract(event: SubmitEvent) {
    event.preventDefault();
    problem = null;
    fields = null;
    try {
      fields = (
        await api<{ fields: Found[] }>("/documents/extract", {
          method: "POST",
          body: { text },
        })
      ).fields;
    } catch (e) {
      problem = messageOf(e);
    }
  }
</script>

<h1>Documents</h1>
<p>
  Paste the text of an invoice or HR form. Fields are read by pattern matching;
  check each against its line. Nothing is stored.
</p>
<ErrorNotice message={problem} />
<form onsubmit={extract} class="stack">
  <label for="text">Document text</label>
  <textarea id="text" rows="10" required maxlength="100000" bind:value={text}
  ></textarea>
  <div>
    <button type="submit" class="button primary">Extract fields</button>
  </div>
</form>

<div aria-live="polite">
  {#if fields}
    {#if fields.length === 0}
      <p>No fields were found.</p>
    {:else}
      <div class="table-scroll">
        <table>
          <caption>Fields found</caption>
          <thead>
            <tr>
              <th scope="col">Field</th><th scope="col">Value</th><th
                scope="col"
              >
                Line
              </th>
            </tr>
          </thead>
          <tbody>
            {#each fields as found (found.field)}
              <tr>
                <th scope="row">{words(found.field)}</th><td>
                  {found.value}
                </td><td>{found.line}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  {/if}
</div>
