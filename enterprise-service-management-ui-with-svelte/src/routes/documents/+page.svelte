<script lang="ts">
  import { api, messageOf } from "#lib/api/client.js";
  import type { Found } from "#lib/api/types.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import { words } from "#lib/format.js";

  let text = $state("");
  let file = $state<File | null>(null);
  let fields = $state<Found[] | null>(null);
  let source = $state<string | null>(null);
  let busy = $state(false);
  let problem = $state<string | null>(null);

  async function extract(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    fields = null;
    source = null;
    try {
      fields = (
        await api<{ fields: Found[] }>("/documents/extract", {
          method: "POST",
          body: { text },
        })
      ).fields;
      source = "text";
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  function toBase64(bytes: Uint8Array): string {
    let binary = "";
    for (let i = 0; i < bytes.length; i += 0x8000) {
      binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
    }
    return btoa(binary);
  }

  function onFileChange(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    file = input.files?.[0] ?? null;
  }

  async function extractUpload(event: SubmitEvent) {
    event.preventDefault();
    if (!file) {
      problem = "Choose a text, CSV, or PDF file first.";
      return;
    }
    busy = true;
    problem = null;
    fields = null;
    source = null;
    try {
      const buf = new Uint8Array(await file.arrayBuffer());
      const contentType =
        file.type ||
        (file.name.toLowerCase().endsWith(".pdf")
          ? "application/pdf"
          : file.name.toLowerCase().endsWith(".csv")
            ? "text/csv"
            : "text/plain");
      const res = await api<{ source: string; fields: Found[] }>(
        "/documents/extract/upload",
        {
          method: "POST",
          body: {
            filename: file.name,
            content_type: contentType,
            data_base64: toBase64(buf),
          },
        },
      );
      fields = res.fields;
      source = res.source;
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }
</script>

<h1>Documents</h1>
<p>
  Upload a text, CSV, or PDF invoice or HR form, or paste its text below. Fields
  are read by pattern matching (with optional OCR sidecar for scanned files);
  check each against its line. Nothing is stored.
</p>
<ErrorNotice message={problem} />

<form onsubmit={extractUpload} class="card stack">
  <h2>Upload a document</h2>
  <label class="field">
    Document file (.txt, .csv, .pdf)
    <input
      type="file"
      accept=".txt,.csv,.pdf,text/plain,text/csv,application/pdf"
      onchange={onFileChange}
    />
  </label>
  <div>
    <button type="submit" class="button primary" disabled={busy}>
      Upload and extract
    </button>
  </div>
</form>

<form onsubmit={extract} class="stack">
  <h2>Or paste document text</h2>
  <label for="text">Document text</label>
  <textarea id="text" rows="10" required maxlength="100000" bind:value={text}
  ></textarea>
  <div>
    <button type="submit" class="button primary" disabled={busy}>
      Extract fields
    </button>
  </div>
</form>

<div aria-live="polite">
  {#if fields}
    {#if source}<p class="muted">Extracted via {source}.</p>{/if}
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
