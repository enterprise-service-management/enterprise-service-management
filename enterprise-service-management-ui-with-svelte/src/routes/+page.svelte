<script lang="ts">
  import { api, messageOf } from "#lib/api/client.js";
  import type { Assistance, CatalogueItem } from "#lib/api/types.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import { words } from "#lib/format.js";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  let message = $state("");
  let answer = $state<Assistance | null>(null);
  let thanked = $state(false);
  let problem = $state<string | null>(null);
  let busy = $state(false);

  const groups = $derived(
    Object.entries(Object.groupBy(data.items, (i) => i.department_name)) as [
      string,
      CatalogueItem[],
    ][],
  );

  async function ask(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    try {
      answer = await api<Assistance>("/assist", {
        method: "POST",
        body: { message },
      });
      thanked = false;
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function feedback(helped: boolean) {
    if (!answer) return;
    try {
      await api(`/assist/${answer.id}/feedback`, {
        method: "POST",
        body: { helped },
      });
      thanked = true;
    } catch (e) {
      problem = messageOf(e);
    }
  }
</script>

<h1>Service portal</h1>
<ErrorNotice message={problem} />

{#if data.notices.length > 0}
  <section class="card stack" aria-labelledby="status-notices-heading">
    <h2 id="status-notices-heading">Service status</h2>
    <ul>
      {#each data.notices as notice (notice.id)}
        <li>
          <span class="meta-pill">{words(notice.severity)}</span>
          <strong>{notice.title}</strong> — {notice.body}
        </li>
      {/each}
    </ul>
  </section>
{/if}

<section aria-labelledby="ask-heading">
  <h2 id="ask-heading">Ask the assistant</h2>
  <form onsubmit={ask} class="stack">
    <label for="question">What do you need help with?</label>
    <textarea
      id="question"
      rows="3"
      maxlength="2000"
      required
      bind:value={message}></textarea>
    <div>
      <button type="submit" class="button primary" disabled={busy}>Ask</button>
    </div>
  </form>

  <div aria-live="polite">
    {#if answer}
      {#if answer.articles.length === 0 && answer.catalogue.length === 0}
        <p>Nothing matched. Choose a request from the catalogue below.</p>
      {/if}
      {#if answer.articles.length > 0}
        <h3>Articles that may answer</h3>
        {#each answer.articles as article (article.id)}
          <details class="card">
            <summary>{article.title}</summary>
            <pre>{article.body}</pre>
          </details>
        {/each}
      {/if}
      {#if answer.catalogue.length > 0}
        <h3>Requests you can make</h3>
        <ul>
          {#each answer.catalogue as item (item.key)}
            <li>
              <a
                href="/request/{encodeURIComponent(
                  item.key,
                )}?subject={encodeURIComponent(
                  message.trim().slice(0, 120),
                )}&description={encodeURIComponent(message.trim())}"
              >
                {item.name}
              </a>
              {item.description}
            </li>
          {/each}
        </ul>
      {/if}
      {#if thanked}
        <p>Thank you for the feedback.</p>
      {:else}
        <p>Did this help?</p>
        <div class="row">
          <button type="button" class="button" onclick={() => feedback(true)}>
            Yes, it helped
          </button>
          <button type="button" class="button" onclick={() => feedback(false)}>
            No, it did not help
          </button>
        </div>
      {/if}
    {/if}
  </div>
</section>

<section aria-labelledby="catalogue-heading">
  <h2 id="catalogue-heading">Service catalogue</h2>
  {#each groups as [department, items] (department)}
    <h3>{department}</h3>
    <ul>
      {#each items as item (item.key)}
        <li>
          <a href="/request/{encodeURIComponent(item.key)}">{item.name}</a>
          {item.description}
        </li>
      {/each}
    </ul>
  {:else}
    <p>The catalogue is empty.</p>
  {/each}
</section>
