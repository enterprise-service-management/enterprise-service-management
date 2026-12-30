import { error, redirect } from "@sveltejs/kit";
import { createOidcCallbackHandler } from "@axa/sveltekit-bff/kit";
import { oidcConfig, oidcOptions } from "#lib/server/config.js";
import { cookieOptions, cookiesFor } from "#lib/server/cookie-config.js";
import { sessions } from "#lib/server/session-store-instance.js";

export const GET = createOidcCallbackHandler({
  redirect,
  error,
  oidcConfig,
  oidcOptions,
  sessions,
  cookiesFor,
  cookieOptions,
});
