<script lang="ts">
  import { enhance } from "$app/forms";
  import { page } from "$app/state";
  import {
    PUBLIC_OIDC_DIRECT_ENABLED,
    PUBLIC_OIDC_DIRECT_PROVIDER,
    PUBLIC_OIDC_SIGNIN_ENABLED,
  } from "$app/env/public";
  import { fromAction } from "svelte/attachments";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import type { ActionData, PageData } from "./$types";

  let { form, data }: { form: ActionData; data: PageData } = $props();

  const provider = PUBLIC_OIDC_DIRECT_PROVIDER || "Microsoft Entra ID";
  const messages: Record<string, string> = {
    oidc: "Sign-in did not succeed. Try again.",
    oidc_denied: "Sign-in was cancelled or refused by the provider.",
    oidc_unavailable: "The sign-in provider cannot be reached just now.",
    ended: "Your sign-in has ended or is not accepted. Sign in again.",
    oidc_idle: "You were signed out after being away. Sign in again.",
  };
  const refused = $derived(messages[page.url.searchParams.get("error") ?? ""]);
</script>

<h1>Sign in</h1>
<ErrorNotice message={form?.error ?? data.problem ?? refused} />
{#if form?.sent}
  <p role="status">
    Check your email for a sign-in link. It works once, for a few minutes.
  </p>
{:else}
  <p>We will email you a link. There is no password.</p>
  <form
    method="POST"
    action="?/link"
    {@attach fromAction(enhance)}
    class="stack"
  >
    <label for="email">Email address</label>
    <input id="email" name="email" type="email" required autocomplete="email" />
    <div>
      <button type="submit" class="button primary">Send sign-in link</button>
    </div>
  </form>
{/if}
{#if PUBLIC_OIDC_DIRECT_ENABLED === "true"}
  <p>
    <a class="button" href="/signin/oidc" data-sveltekit-reload>
      Sign in with {provider}
    </a>
  </p>
{/if}
{#if PUBLIC_OIDC_SIGNIN_ENABLED === "true"}
  <p>
    <a class="button" href="/signin/sso" data-sveltekit-reload>
      Sign in with single sign-on
    </a>
  </p>
{/if}
