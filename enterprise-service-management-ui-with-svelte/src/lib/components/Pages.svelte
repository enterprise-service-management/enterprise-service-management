<script lang="ts">
  import { page as current } from "$app/state";
  import { pageHref } from "#lib/paging.js";

  let {
    name,
    path,
    page,
    more,
  }: { name: string; path: string; page: number; more: boolean } = $props();
</script>

{#if page > 1 || more}
  <nav aria-label="Pages of {name}" class="row">
    {#if page > 1}
      <a href={pageHref(path, current.url.searchParams, page - 1)}>
        Previous page
      </a>
    {/if}
    <span>Page {page}</span>
    {#if more}
      <a href={pageHref(path, current.url.searchParams, page + 1)}>
        Next page
      </a>
    {/if}
  </nav>
{/if}
