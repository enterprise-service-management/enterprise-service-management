<script lang="ts">
  import { ErrorSummary } from "@lilydesignsystem/svelte-headless";

  let { message = null }: { message?: string | null } = $props();
</script>

{#if message}
  <ErrorSummary title="There is a problem" class="card">
    <p class="field-error">{message}</p>
  </ErrorSummary>
{/if}
