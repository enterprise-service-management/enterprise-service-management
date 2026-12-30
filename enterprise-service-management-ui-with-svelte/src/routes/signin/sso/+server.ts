import { error, redirect } from "@sveltejs/kit";
import { createSsoHandler } from "@axa/sveltekit-bff/kit";
import { PUBLIC_OIDC_SIGNIN_ENABLED } from "$app/env/public";
import { authClient } from "#lib/server/auth.js";

export const GET = createSsoHandler({
  redirect,
  error,
  enabled: () => PUBLIC_OIDC_SIGNIN_ENABLED === "true",
  auth: authClient,
});
