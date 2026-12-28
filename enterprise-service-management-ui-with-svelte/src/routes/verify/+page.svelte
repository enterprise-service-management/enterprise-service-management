<script lang="ts">
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();
</script>

<h1>Sign-in link</h1>
<ErrorNotice message={data.problem} />
<p><a class="button" href="/signin">Request a new link</a></p>
