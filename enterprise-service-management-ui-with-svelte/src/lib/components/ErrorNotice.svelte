<script lang="ts">
  import { ErrorSummary } from "@lilydesignsystem/svelte-headless";

  export type ErrorNoticeItem = string | { text: string; href?: string };

  let {
    title = "There is a problem",
    message = null,
    errors = undefined,
  }: {
    title?: string;
    message?: string | null;
    errors?: readonly ErrorNoticeItem[];
  } = $props();

  const items = $derived<readonly { text: string; href?: string }[]>([
    ...(message ? [{ text: message }] : []),
    ...(errors ?? [])
      .map((item) => (typeof item === "string" ? { text: item } : item))
      .filter((item) => item.text.trim() !== ""),
  ]);

  const single = $derived(items.length === 1 ? items[0] : undefined);

  let summary: { focus: HTMLElement["focus"] } | undefined = $state();

  export function focus(options?: Parameters<HTMLElement["focus"]>[0]) {
    summary?.focus(options);
  }
</script>

{#if items.length > 0}
  <ErrorSummary bind:this={summary} {title} class="error-notice">
    {#if single && !single.href}
      <p class="field-error">{single.text}</p>
    {:else}
      <ul>
        {#each items as item, index (index)}
          <li>
            {#if item.href}
              <a href={item.href}>{item.text}</a>
            {:else}
              <span class="field-error">{item.text}</span>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </ErrorSummary>
{/if}
