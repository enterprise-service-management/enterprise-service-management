// The emailed link lands at /verify?token=… . The server redeems the single-use
// token and re-hosts the session id as an httpOnly cookie on this origin.
import { redirect } from "@sveltejs/kit";
import type { PageServerLoad } from "./$types";
import { verifyMagicLink } from "#lib/server/auth.js";
import { cookieOptions, cookiesFor } from "#lib/server/cookie-config.js";
import {
  CSRF_COOKIE,
  cookieFromResponse,
  SESSION_COOKIE,
} from "#lib/server/session.js";

export const load: PageServerLoad = async ({ url, fetch, cookies }) => {
  const title = "Sign-in link";
  const token = url.searchParams.get("token");
  if (!token) return { title, problem: "This sign-in link is incomplete." };
  let upstream: Response;
  try {
    upstream = await verifyMagicLink(fetch, token);
  } catch {
    // Not the link's fault, so do not say it is.
    return { title, problem: "Sign-in is unavailable just now. Try again." };
  }
  const sid = upstream.ok ? cookieFromResponse(upstream, SESSION_COOKIE) : null;
  if (!sid) {
    return { title, problem: "This sign-in link is not valid or has expired." };
  }
  const names = cookiesFor(url);
  cookies.set(names.session, sid, cookieOptions(url));
  // httpOnly like the session: only this server ever sends it back.
  const csrf = cookieFromResponse(upstream, CSRF_COOKIE);
  if (csrf) cookies.set(names.csrf, csrf, cookieOptions(url));
  else cookies.delete(names.csrf, cookieOptions(url));
  redirect(303, "/");
};
