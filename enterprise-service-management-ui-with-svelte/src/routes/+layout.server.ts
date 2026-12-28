import type { LayoutServerLoad } from "./$types";
import { apiUrl } from "#lib/server/config.js";
import { cookieName, cookieOptions } from "#lib/server/session.js";
import { isHttps } from "#lib/security-headers.js";
import type { Me } from "#lib/api/types.js";

export const load: LayoutServerLoad = async ({
  locals,
  cookies,
  url,
  request,
  depends,
}) => {
  depends("app:session");
  const signedOut = { me: null as Me | null, problem: null as string | null };
  if (!locals.token) return signedOut;
  let response: Response;
  try {
    response = await globalThis.fetch(`${apiUrl()}/api/me`, {
      headers: { authorization: `Bearer ${locals.token}` },
      redirect: "manual",
      signal: AbortSignal.timeout(10_000),
    });
  } catch {
    return { ...signedOut, problem: "The service could not be reached." };
  }
  if (response.status === 401) {
    const https = isHttps(url, request.headers.get("x-forwarded-proto"));
    cookies.delete(cookieName(https), cookieOptions(https));
    return {
      ...signedOut,
      problem: "Your token is no longer accepted. Sign in again.",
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
