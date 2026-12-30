<script lang="ts">
  import { invalidateAll } from "$app/navigation";
  import { api, messageOf } from "#lib/api/client.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  let key = $state("");
  let name = $state("");
  let systemKind = $state<"hris" | "erp" | "crm" | "idp" | "ipaas" | "custom">(
    "hris",
  );
  let endpointUrl = $state("");
  let allowedDepartments = $state<string[]>([]);
  let busy = $state(false);
  let problem = $state<string | null>(null);
  let saved = $state("");
  let revealedSecret = $state<string | null>(null);

  function toggleDept(deptKey: string) {
    allowedDepartments = allowedDepartments.includes(deptKey)
      ? allowedDepartments.filter((d) => d !== deptKey)
      : [...allowedDepartments, deptKey];
  }

  async function register(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    saved = "";
    revealedSecret = null;
    try {
      const res = await api<{ key: string; secret: string }>("/connectors", {
        method: "POST",
        body: {
          key: key.trim(),
          name: name.trim(),
          system_kind: systemKind,
          endpoint_url: endpointUrl.trim(),
          allowed_departments: allowedDepartments,
        },
      });
      saved = `Registered connector "${res.key}". Copy the signing secret below — it will not be shown again.`;
      revealedSecret = res.secret;
      key = "";
      name = "";
      endpointUrl = "";
      allowedDepartments = [];
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function remove(id: string, connKey: string) {
    busy = true;
    problem = null;
    saved = "";
    try {
      await api(`/connectors/${id}`, { method: "DELETE" });
      saved = `Deleted connector "${connKey}".`;
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }
</script>

<h1>External system-of-record connectors</h1>
<p>
  Register HRIS, ERP, CRM, IdP or iPaaS webhook targets with at-rest encrypted
  HMAC-SHA256 signing secrets and department allow-lists.
</p>
<ErrorNotice message={problem} />
{#if saved}<p role="status">{saved}</p>{/if}
{#if revealedSecret}
  <section class="card" aria-labelledby="connector-secret-heading">
    <h2 id="connector-secret-heading">One-time signing secret</h2>
    <p><code>{revealedSecret}</code></p>
  </section>
{/if}

<div class="table-scroll">
  <table>
    <caption>Registered connectors</caption>
    <thead>
      <tr>
        <th scope="col">Key</th>
        <th scope="col">Name</th>
        <th scope="col">System</th>
        <th scope="col">Endpoint URL</th>
        <th scope="col">Allowed departments</th>
        <th scope="col">Action</th>
      </tr>
    </thead>
    <tbody>
      {#each data.connectors as c (c.id)}
        <tr>
          <th scope="row">{c.key}</th>
          <td>{c.name}</td>
          <td>{c.system_kind.toUpperCase()}</td>
          <td>{c.endpoint_url}</td>
          <td>
            {c.allowed_departments.length > 0
              ? c.allowed_departments.join(", ")
              : "All departments"}
          </td>
          <td>
            <button
              type="button"
              class="button"
              disabled={busy}
              aria-label="Delete connector {c.key}"
              onclick={() => remove(c.id, c.key)}
            >
              Delete
            </button>
          </td>
        </tr>
      {:else}
        <tr><td colspan="6">No connectors registered yet.</td></tr>
      {/each}
    </tbody>
  </table>
</div>

<h2>Register a connector</h2>
<form onsubmit={register} class="stack">
  <div class="row">
    <label class="field">
      Connector key (lowercase slug)
      <input
        required
        maxlength="64"
        bind:value={key}
        placeholder="workday-hris"
      />
    </label>
    <label class="field">
      Display name
      <input required maxlength="200" bind:value={name} />
    </label>
    <label class="field">
      System kind
      <select bind:value={systemKind}>
        <option value="hris">HRIS</option>
        <option value="erp">ERP</option>
        <option value="crm">CRM</option>
        <option value="idp">Identity provider (IdP)</option>
        <option value="ipaas">iPaaS</option>
        <option value="custom">Custom</option>
      </select>
    </label>
  </div>
  <label class="field">
    Endpoint URL (HTTPS)
    <input
      type="url"
      required
      bind:value={endpointUrl}
      placeholder="https://hris.example.org/hooks/esm"
    />
  </label>
  <fieldset class="stack">
    <legend>Allowed departments (leave unchecked to allow all)</legend>
    <div class="row">
      {#each data.departments as d (d.key)}
        <label>
          <input
            type="checkbox"
            checked={allowedDepartments.includes(d.key)}
            onchange={() => toggleDept(d.key)}
          />
          {d.name} ({d.key})
        </label>
      {/each}
    </div>
  </fieldset>
  <div>
    <button type="submit" class="button primary" disabled={busy}>
      Register connector
    </button>
  </div>
</form>
