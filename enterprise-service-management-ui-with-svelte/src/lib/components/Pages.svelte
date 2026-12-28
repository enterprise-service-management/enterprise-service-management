<script lang="ts">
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
      <a href={page === 2 ? path : `${path}?page=${page - 1}`}>Previous page</a>
    {/if}
    <span>Page {page}</span>
    {#if more}
      <a href="{path}?page={page + 1}">Next page</a>
    {/if}
  </nav>
{/if}
