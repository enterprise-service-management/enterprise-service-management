import { redirect } from "@sveltejs/kit";
import { createBffHandle } from "@axa/sveltekit-bff/kit";
import { oidcOptions } from "#lib/server/config.js";
import { cookieOptions, cookiesFor } from "#lib/server/cookie-config.js";
import { sessions } from "#lib/server/session-store-instance.js";

export const handle = createBffHandle({
  redirect,
  cookiesFor,
  cookieOptions,
  oidcOptions,
  sessions,
  openPaths: ["/signin", "/verify"],
});
