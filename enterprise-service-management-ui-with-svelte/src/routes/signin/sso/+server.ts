// Single sign-on through the authentication service's own OpenID Connect federation.
import type { RequestHandler } from "./$types";
import { error, redirect } from "@sveltejs/kit";
import { PUBLIC_OIDC_SIGNIN_ENABLED } from "$app/env/public";
import { oidcLoginUrl } from "#lib/server/auth.js";

export const GET: RequestHandler = ({ url }) => {
  if (PUBLIC_OIDC_SIGNIN_ENABLED !== "true") {
    error(404, "SSO sign-in is not enabled for this deployment");
  }
  redirect(303, oidcLoginUrl(url.origin), { external: true });
};
