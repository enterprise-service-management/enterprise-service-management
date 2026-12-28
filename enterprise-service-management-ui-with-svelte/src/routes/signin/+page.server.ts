import { fail, redirect } from "@sveltejs/kit";
import type { Actions } from "./$types";
import { apiUrl } from "#lib/server/config.js";
import { cleanToken, cookieName, cookieOptions } from "#lib/server/session.js";
import { isHttps } from "#lib/security-headers.js";

export const actions: Actions = {
  signin: async ({ request, cookies, url }) => {
    const form = await request.formData();
    const token = cleanToken(String(form.get("token") ?? ""));
    if (!token) {
      return fail(400, {
        error: "Paste one token, with no spaces, of at most 3800 characters.",
      });
    }
    let response: Response;
    try {
      response = await globalThis.fetch(`${apiUrl()}/api/me`, {
        headers: { authorization: `Bearer ${token}` },
        redirect: "manual",
        signal: AbortSignal.timeout(10_000),
      });
    } catch {
      return fail(502, { error: "The service could not be reached." });
    }
    if (!response.ok) {
      return fail(400, {
        error:
          response.status === 401 || response.status === 403
            ? "That token was not accepted."
            : `The service answered ${response.status}.`,
      });
    }
    const https = isHttps(url, request.headers.get("x-forwarded-proto"));
    cookies.set(cookieName(https), token, cookieOptions(https));
    redirect(303, "/");
  },
  signout: async ({ request, cookies, url }) => {
    const https = isHttps(url, request.headers.get("x-forwarded-proto"));
    cookies.delete(cookieName(https), cookieOptions(https));
    redirect(303, "/signin");
  },
};
