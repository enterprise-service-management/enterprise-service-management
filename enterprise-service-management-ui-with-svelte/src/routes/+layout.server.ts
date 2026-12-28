import { redirect } from "@sveltejs/kit";
import type { LayoutServerLoad } from "./$types";
import { bearerFor, signedIn } from "#lib/server/bearer.js";
import { apiUrl } from "#lib/server/config.js";
import { cookieOptions, cookiesFor } from "#lib/server/cookie-config.js";
import type { Me } from "#lib/api/types.js";

export const load: LayoutServerLoad = async ({
  locals,
  cookies,
  url,
  fetch,
  depends,
}) => {
  depends("app:session");
  const signedOut = { me: null as Me | null, problem: null as string | null };
  if (!signedIn(locals)) return signedOut;
  // Without its cookies the browser is signed out, and the sign-in page says why.
  const ended = (): never => {
    const names = cookiesFor(url);
    cookies.delete(names.session, cookieOptions(url));
    cookies.delete(names.csrf, cookieOptions(url));
    cookies.delete(names.oidc, cookieOptions(url));
    redirect(303, "/signin?error=ended");
  };
  let token: string | null;
  try {
    token = await bearerFor(locals, fetch);
  } catch (e) {
    console.error(`the layout shows no user: ${(e as Error).message}`);
    return { ...signedOut, problem: "Sign-in could not be checked just now." };
  }
  if (!token) return ended();
  let response: Response;
  try {
    response = await globalThis.fetch(`${apiUrl()}/api/me`, {
      headers: { authorization: `Bearer ${token}` },
      redirect: "manual",
      signal: AbortSignal.timeout(10_000),
    });
  } catch {
    return { ...signedOut, problem: "The service could not be reached." };
  }
  if (response.status === 401) return ended();
  if (response.status === 403) {
    return {
      ...signedOut,
      problem:
        "Your account has no access here. An administrator must give it a tenant.",
    };
  }
  if (!response.ok) {
    return {
      ...signedOut,
      problem: `The service refused your sign-in (${response.status}).`,
    };
  }
  return { ...signedOut, me: (await response.json()) as Me };
};
