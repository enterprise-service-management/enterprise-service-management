<script lang="ts">
  import { page } from "$app/state";
</script>

<h1>Problem {page.status}</h1>
<p>{page.error?.message}</p>
<p><a href="/">Back to the service portal</a></p>
