// The session is the pasted PASETO in an httpOnly cookie. The browser's
// scripts cannot read it, and only this server sends it to the API.

/** Browsers keep about 4096 bytes per cookie, name and attributes included. */
export const MAX_TOKEN_LENGTH = 3800;

export function cookieName(https: boolean): string {
  return https ? "__Host-esm_session" : "esm_session";
}

export function cookieOptions(https: boolean) {
  return { path: "/", httpOnly: true, secure: https, sameSite: "lax" } as const;
}

/** A token is one run of visible ASCII, so it is safe inside a header. */
export function cleanToken(raw: string): string | null {
  const token = raw.trim().replace(/^Bearer\s+/i, "");
  if (!token || token.length > MAX_TOKEN_LENGTH) return null;
  return /^[\x21-\x7e]+$/.test(token) ? token : null;
}
