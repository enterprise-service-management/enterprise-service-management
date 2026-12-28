<script lang="ts">
  import { enhance } from "$app/forms";
  import { fromAction } from "svelte/attachments";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import type { ActionData, PageData } from "./$types";

  let { form, data }: { form: ActionData; data: PageData } = $props();
</script>

<h1>Sign in</h1>
<p>
  There is no sign-in service yet. Paste a PASETO access token for this service;
  it is kept in a cookie that page scripts cannot read.
</p>
<ErrorNotice message={form?.error ?? data.problem} />
<form
  method="POST"
  action="?/signin"
  {@attach fromAction(enhance)}
  class="stack"
>
  <label for="token">Access token</label>
  <textarea
    id="token"
    name="token"
    rows="4"
    required
    autocomplete="off"
    spellcheck="false"></textarea>
  <div><button type="submit" class="button primary">Sign in</button></div>
</form>
