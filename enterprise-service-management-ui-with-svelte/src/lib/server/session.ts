// BFF server-side session helpers (never imported by browser code).
//
// The durable session lives in the authentication service; the browser
// holds only an opaque session id in the httpOnly `__Host-mxi_session`
// cookie The SvelteKit
// server reads/sets that cookie and exchanges it for short-lived PASETO
// tokens server-side — the browser never sees a token.

/** The authentication service's own session cookie name: what it sets on a sign-in response and what the BFF sends it back.
 *  Fixed by that service. The cookies the browser holds are named by `cookie-policy.ts`. */
export const SESSION_COOKIE = "__Host-mxi_session";

/** The authentication service's CSRF cookie, set beside the session cookie. */
export const CSRF_COOKIE = "__Host-mxi_csrf";

/** Extract one cookie from a single `Set-Cookie` header line. */
export function parseCookie(setCookie: string, name: string): string | null {
  const prefix = `${name}=`;
  const segment = setCookie
    .split(";")
    .map((s) => s.trim())
    .find((s) => s.startsWith(prefix));
  const value = segment?.slice(prefix.length);
  return value ? value : null;
}

/** Find a cookie across all `Set-Cookie` lines of an upstream response. */
export function cookieFromResponse(
  response: Response,
  name: string,
): string | null {
  const headers = response.headers as Headers & {
    getSetCookie?: () => string[];
  };
  const lines = headers.getSetCookie?.() ?? [
    response.headers.get("set-cookie") ?? "",
  ];
  for (const line of lines) {
    const value = parseCookie(line, name);
    if (value) return value;
  }
  return null;
}
