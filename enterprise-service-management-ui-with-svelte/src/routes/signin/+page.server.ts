import { fail, redirect } from "@sveltejs/kit";
import type { Actions } from "./$types";
import {
  AuthUnavailable,
  requestMagicLink,
  signout,
} from "#lib/server/auth.js";
import { oidcConfig, oidcOptions } from "#lib/server/config.js";
import { cookieOptions, cookiesFor } from "#lib/server/cookie-config.js";
import { providerMetadata } from "#lib/server/oidc-session.js";
import { sessions } from "#lib/server/session-store-instance.js";

export const actions: Actions = {
  link: async ({ request, fetch, url }) => {
    const form = await request.formData();
    const email = String(form.get("email") ?? "").trim();
    if (!email) return fail(400, { error: "Enter your email address." });
    try {
      // The link in the email comes back to this app's own /verify.
      if (await requestMagicLink(fetch, email, url.origin))
        return { sent: true };
      return fail(400, { error: "A sign-in link could not be sent." });
    } catch (e) {
      console.error(`no sign-in link sent: ${(e as Error).message}`);
      return e instanceof AuthUnavailable && e.status === 429
        ? fail(429, {
            error: "Too many requests. Wait a little and try again.",
          })
        : fail(503, { error: "Sign-in is unavailable just now. Try again." });
    }
  },
  signout: async ({ locals, fetch, cookies, url }) => {
    const names = cookiesFor(url);
    // First, whatever the services say: without its cookies this browser is signed out.
    cookies.delete(names.session, cookieOptions(url));
    cookies.delete(names.csrf, cookieOptions(url));
    cookies.delete(names.oidc, cookieOptions(url));
    if (locals.sessionId) {
      try {
        await signout(fetch, locals.sessionId, locals.csrf);
      } catch (e) {
        console.error(`sign-out: the session stays: ${(e as Error).message}`);
      }
    }
    if (locals.oidc) {
      const { id, idToken } = locals.oidc;
      await sessions().delete(id);
      const cfg = oidcConfig();
      // Ending the provider's session too is opt-in: it must know our return address.
      if (cfg && oidcOptions().endProviderSession) {
        let target: string | null = null;
        try {
          const meta = await providerMetadata(fetch, cfg.issuer);
          if (meta.end_session_endpoint) {
            const q = new URLSearchParams({
              post_logout_redirect_uri: `${url.origin}/signin`,
            });
            if (idToken) q.set("id_token_hint", idToken);
            else q.set("client_id", cfg.clientId);
            const sep = meta.end_session_endpoint.includes("?") ? "&" : "?";
            target = `${meta.end_session_endpoint}${sep}${q}`;
          }
        } catch (e) {
          console.error(`sign-out at the provider: ${(e as Error).message}`);
        }
        if (target) redirect(303, target, { external: true });
      }
    }
    redirect(303, "/signin");
  },
};
