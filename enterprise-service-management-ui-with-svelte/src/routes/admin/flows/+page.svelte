<script lang="ts">
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import type { GuidedFlow } from "#lib/api/types.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  interface OptionDraft {
    label: string;
    next: string;
  }

  interface NodeDraft {
    id: string;
    prompt: string;
    options: OptionDraft[];
    resolution: string;
    catalogue_key: string;
  }

  function defaultNodes(): NodeDraft[] {
    return [
      {
        id: "start",
        prompt: "What happens when you try?",
        options: [
          { label: "Shows an error", next: "escalate" },
          { label: "Not connected", next: "fix" },
        ],
        resolution: "",
        catalogue_key: "",
      },
      {
        id: "fix",
        prompt: "Reconnect and try again",
        options: [],
        resolution: "Reconnect to the network and retry.",
        catalogue_key: "",
      },
      {
        id: "escalate",
        prompt: "Raise a request with the service desk",
        options: [],
        resolution: "",
        catalogue_key: "",
      },
    ];
  }

  let key = $state("");
  let title = $state("");
  let description = $state("");
  let department = $state("");
  let fallbackCatalogueKey = $state("");
  let startNode = $state("start");
  let published = $state(true);
  let nodes = $state<NodeDraft[]>(defaultNodes());
  let busy = $state(false);
  let problem = $state<string | null>(null);
  let saved = $state("");

  function resetForm() {
    key = "";
    title = "";
    description = "";
    department = "";
    fallbackCatalogueKey = "";
    startNode = "start";
    published = true;
    nodes = defaultNodes();
    problem = null;
    saved = "";
  }

  function editFlow(flow: GuidedFlow) {
    key = flow.key;
    title = flow.title;
    description = flow.description ?? "";
    department = flow.department;
    fallbackCatalogueKey = flow.fallback_catalogue_key ?? "";
    startNode = flow.start_node;
    published = flow.published;
    nodes = flow.nodes.map((n) => ({
      id: n.id,
      prompt: n.prompt,
      options: (n.options ?? []).map((o) => ({ label: o.label, next: o.next })),
      resolution: n.resolution ?? "",
      catalogue_key: n.catalogue_key ?? "",
    }));
    problem = null;
    saved = "";
  }

  function addNode() {
    nodes = [
      ...nodes,
      {
        id: `step-${nodes.length + 1}`,
        prompt: "",
        options: [],
        resolution: "",
        catalogue_key: "",
      },
    ];
  }

  function removeNode(index: number) {
    nodes = nodes.filter((_, i) => i !== index);
  }

  function addOption(nodeIndex: number) {
    const target = nodes[nodeIndex];
    if (!target) return;
    target.options = [...target.options, { label: "", next: "" }];
  }

  function removeOption(nodeIndex: number, optIndex: number) {
    const target = nodes[nodeIndex];
    if (!target) return;
    target.options = target.options.filter((_, i) => i !== optIndex);
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    saved = "";
    try {
      await api("/flows", {
        method: "POST",
        body: {
          key: key.trim(),
          title: title.trim(),
          description: description.trim(),
          department,
          fallback_catalogue_key: fallbackCatalogueKey.trim() || null,
          start_node: startNode.trim(),
          published,
          nodes: nodes.map((n) => ({
            id: n.id.trim(),
            prompt: n.prompt.trim(),
            options: n.options
              .filter((o) => o.label.trim() && o.next.trim())
              .map((o) => ({ label: o.label.trim(), next: o.next.trim() })),
            resolution: n.resolution.trim() || null,
            catalogue_key: n.catalogue_key.trim() || null,
          })),
        },
      });
      saved = `Saved guided flow "${key.trim()}".`;
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function remove(id: string, flowKey: string) {
    busy = true;
    problem = null;
    saved = "";
    try {
      await api(`/flows/${id}`, { method: "DELETE" });
      saved = `Deleted guided flow "${flowKey}".`;
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }
</script>

<h1>Guided troubleshooting flows</h1>
<p>
  Build acyclic decision trees that help employees resolve common issues on
  their own or jump straight into a pre-filled request form.
</p>
<ErrorNotice message={problem} />
{#if saved}<p role="status">{saved}</p>{/if}

<div class="table-scroll">
  <table>
    <caption>Guided flows</caption>
    <thead>
      <tr>
        <th scope="col">Key</th>
        <th scope="col">Title</th>
        <th scope="col">Department</th>
        <th scope="col">Steps</th>
        <th scope="col">Status</th>
        <th scope="col">Actions</th>
      </tr>
    </thead>
    <tbody>
      {#each data.flows as flow (flow.id)}
        <tr>
          <th scope="row">{flow.key}</th>
          <td>{flow.title}</td>
          <td>{flow.department_name}</td>
          <td>{flow.nodes.length}</td>
          <td>{flow.published ? "Published" : "Draft"}</td>
          <td>
            <div class="row">
              <button
                type="button"
                class="button"
                disabled={busy}
                onclick={() => editFlow(flow)}
              >
                Edit {flow.key}
              </button>
              <button
                type="button"
                class="button"
                disabled={busy}
                aria-label="Delete flow {flow.key}"
                onclick={() => remove(flow.id, flow.key)}
              >
                Delete
              </button>
            </div>
          </td>
        </tr>
      {:else}
        <tr><td colspan="6">No guided flows yet.</td></tr>
      {/each}
    </tbody>
  </table>
</div>

<p>
  <button type="button" class="button" onclick={resetForm}>
    Start a new flow
  </button>
</p>

<h2>Save a guided flow</h2>
<form onsubmit={save} class="stack">
  <div class="row">
    <label class="field">
      Flow key (lowercase slug)
      <input
        required
        maxlength="64"
        bind:value={key}
        placeholder="printer-fix"
      />
    </label>
    <label class="field">
      Flow title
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
    <label class="field">
      Start node ID
      <input required bind:value={startNode} />
    </label>
  </div>
  <div class="row">
    <label class="field">
      Description (optional)
      <input maxlength="500" bind:value={description} />
    </label>
    <label class="field">
      Fallback catalogue item (optional)
      <select bind:value={fallbackCatalogueKey}>
        <option value="">None</option>
        {#each data.catalogue as item (item.key)}
          <option value={item.key}>{item.name} ({item.key})</option>
        {/each}
      </select>
    </label>
    <label>
      <input type="checkbox" bind:checked={published} /> Published to employees
    </label>
  </div>

  <h3>Decision-tree steps</h3>
  {#each nodes as node, i (i)}
    <fieldset class="card stack">
      <legend>Node {i + 1}: {node.id || "unnamed"}</legend>
      <div class="row">
        <label class="field">
          Node ID
          <input required bind:value={node.id} />
        </label>
        <label class="field">
          Question or guidance prompt
          <input required bind:value={node.prompt} />
        </label>
      </div>
      <div class="row">
        <label class="field">
          Leaf resolution text (optional)
          <input
            bind:value={node.resolution}
            placeholder="Self-service fix when there are no further choices"
          />
        </label>
        <label class="field">
          Leaf catalogue item (optional)
          <select bind:value={node.catalogue_key}>
            <option value="">None</option>
            {#each data.catalogue as item (item.key)}
              <option value={item.key}>{item.name} ({item.key})</option>
            {/each}
          </select>
        </label>
      </div>

      {#if node.options.length > 0}
        <div class="stack">
          <strong>Choices</strong>
          {#each node.options as opt, oi (oi)}
            <div class="row">
              <label class="field">
                Choice label
                <input required bind:value={opt.label} />
              </label>
              <label class="field">
                Next node ID
                <input required bind:value={opt.next} />
              </label>
              <button
                type="button"
                class="button"
                onclick={() => removeOption(i, oi)}
              >
                Remove choice
              </button>
            </div>
          {/each}
        </div>
      {/if}

      <div class="row">
        <button type="button" class="button" onclick={() => addOption(i)}>
          Add choice to {node.id || `node ${i + 1}`}
        </button>
        {#if nodes.length > 1}
          <button type="button" class="button" onclick={() => removeNode(i)}>
            Remove node {i + 1}
          </button>
        {/if}
      </div>
    </fieldset>
  {/each}

  <div class="row">
    <button type="button" class="button" onclick={addNode}>Add node</button>
    <button type="submit" class="button primary" disabled={busy}>
      Save flow
    </button>
  </div>
</form>
