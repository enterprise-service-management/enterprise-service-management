<script lang="ts">
  import { page } from "$app/state";
  import type { Snippet } from "svelte";

  let { children }: { children: Snippet } = $props();
</script>

<!-- Draft comments and task notes belong to one case, even across links. -->
{#key page.params.id}
  {@render children()}
{/key}
