<script lang="ts">
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  const ALL_TOOLS = [
    { key: "set_priority", label: "Set case priority" },
    { key: "assign_case", label: "Assign case" },
    { key: "comment_draft", label: "Add internal comment draft" },
    { key: "draft_kb", label: "Draft unpublished KB article" },
  ] as const;

  let semanticEnabled = $derived(data.semanticEnabled);
  let enabled = $derived(data.policy.enabled);
  let providerUrl = $derived(data.policy.provider_url ?? "");
  let model = $derived(data.policy.model ?? "");
  let apiKey = $state("");
  let allowRestricted = $derived(data.policy.allow_restricted);
  let allowedTools = $derived<string[]>([...data.policy.allowed_tools]);
  let maxActionsPerDay = $derived(String(data.policy.max_actions_per_day));

  let busy = $state(false);
  let problem = $state<string | null>(null);
  let saved = $state("");

  function toggleTool(tool: string) {
    if (allowedTools.includes(tool)) {
      allowedTools = allowedTools.filter((t) => t !== tool);
    } else {
      allowedTools = [...allowedTools, tool];
    }
  }

  async function saveSemantic(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    saved = "";
    try {
      await api("/settings/semantic", {
        method: "PUT",
        body: { enabled: semanticEnabled },
      });
      saved = semanticEnabled
        ? "Enabled local semantic duplicate detection."
        : "Disabled local semantic duplicate detection.";
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function savePolicy(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    saved = "";
    try {
      await api("/ai/policy", {
        method: "PUT",
        body: {
          enabled,
          provider_url: providerUrl.trim() || null,
          model: model.trim(),
          ...(apiKey.trim() ? { api_key: apiKey.trim() } : {}),
          allow_restricted: allowRestricted,
          allowed_tools: allowedTools,
          max_actions_per_day: Number(maxActionsPerDay) || 50,
        },
      });
      apiKey = "";
      saved = "Saved tenant AI policy.";
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }
</script>

<h1>AI &amp; semantic settings</h1>
<p>
  Control local duplicate detection and opt-in tenant-owned AI assistance
  (OQ-3). All external AI calls remain off by default, internal staff notes are
  never sent, and restricted departments stay excluded unless explicitly opted
  in.
</p>
<ErrorNotice message={problem} />
{#if saved}<p role="status">{saved}</p>{/if}

<section class="card stack">
  <h2>Local semantic duplicate detection</h2>
  <p class="muted">
    Runs entirely inside this service and PostgreSQL using deterministic local
    feature vectors (zero external API calls). Respects forced row-level
    security and restricted departments.
  </p>
  <form onsubmit={saveSemantic} class="row">
    <label>
      <input type="checkbox" bind:checked={semanticEnabled} />
      Enable local semantic duplicate-ticket detection
    </label>
    <button type="submit" class="button" disabled={busy}>
      Save semantic setting
    </button>
  </form>
</section>

<section class="card stack">
  <h2>Opt-in tenant AI / LLM policy</h2>
  <form onsubmit={savePolicy} class="stack">
    <label>
      <input type="checkbox" bind:checked={enabled} />
      Enable tenant-owned AI assistance
    </label>
    <div class="row">
      <label class="field">
        OpenAI-compatible endpoint URL (HTTPS)
        <input
          type="url"
          bind:value={providerUrl}
          placeholder="https://llm.internal.example.gov.uk/v1/chat/completions"
        />
      </label>
      <label class="field">
        Model identifier
        <input bind:value={model} placeholder="sovereign-llm-v1" />
      </label>
    </div>
    <div class="row">
      <label class="field">
        Provider API key ({data.policy.has_api_key
          ? "stored — leave blank to keep"
          : "optional"})
        <input
          type="password"
          autocomplete="new-password"
          bind:value={apiKey}
        />
      </label>
      <label class="field">
        Daily guardrailed action proposal cap
        <input
          type="number"
          min="1"
          max="10000"
          required
          bind:value={maxActionsPerDay}
        />
      </label>
    </div>
    <label>
      <input type="checkbox" bind:checked={allowRestricted} />
      Allow restricted-department cases to use AI assistance (internal staff notes
      remain excluded)
    </label>

    <fieldset class="stack">
      <legend>
        Allow-listed guardrailed agentic tools (human approval required)
      </legend>
      {#each ALL_TOOLS as tool (tool.key)}
        <label>
          <input
            type="checkbox"
            checked={allowedTools.includes(tool.key)}
            onchange={() => toggleTool(tool.key)}
          />
          {tool.label} ({tool.key})
        </label>
      {/each}
    </fieldset>

    <div>
      <button type="submit" class="button primary" disabled={busy}>
        Save AI policy
      </button>
    </div>
  </form>
</section>
