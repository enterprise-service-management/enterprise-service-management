import type { Handle } from "@sveltejs/kit/hooks";
import { redirect } from "@sveltejs/kit";
import { applySecurityHeaders, isHttps } from "#lib/security-headers.js";
import { signedIn } from "#lib/server/bearer.js";
import { oidcOptions } from "#lib/server/config.js";
import { cookieOptions, cookiesFor } from "#lib/server/cookie-config.js";
import { sessions } from "#lib/server/session-store-instance.js";

/** Pages a person without a session may open. */
const OPEN = ["/signin", "/verify"];

export const handle: Handle = async ({ event, resolve }) => {
  const https = isHttps(
    event.url,
    event.request.headers.get("x-forwarded-proto"),
  );
  const names = cookiesFor(event.url);
  sessions().setIdleSeconds(oidcOptions().idleSeconds);
  event.locals.sessionId = event.cookies.get(names.session) ?? null;
  event.locals.csrf = event.cookies.get(names.csrf) ?? null;
  const oidcCookie = event.cookies.get(names.oidc);
  try {
    event.locals.oidc = await sessions().get(oidcCookie);
  } catch (e) {
    console.error(`session store unavailable: ${(e as Error).message}`);
    event.locals.oidc = null;
    event.locals.oidcUnavailable = true;
  }

  const { pathname } = event.url;
  const reading = event.request.method === "GET";
  const open = OPEN.some((p) => pathname === p || pathname.startsWith(`${p}/`));
  const idle = !event.locals.oidc && (await sessions().endedIdle(oidcCookie));
  if (idle) event.cookies.delete(names.oidc, cookieOptions(event.url));
  if (
    reading &&
    !signedIn(event.locals) &&
    event.route.id !== null &&
    !open &&
    !pathname.startsWith("/api/")
  ) {
    redirect(303, idle ? "/signin?error=oidc_idle" : "/signin");
  }

  const response = await resolve(event);
  applySecurityHeaders(response.headers, https);
  return response;
};
