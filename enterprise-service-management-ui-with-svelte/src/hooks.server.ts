import type { Handle } from "@sveltejs/kit/hooks";
import { redirect } from "@sveltejs/kit";
import { applySecurityHeaders, isHttps } from "#lib/security-headers.js";
import { cookieName } from "#lib/server/session.js";

export const handle: Handle = async ({ event, resolve }) => {
  const https = isHttps(
    event.url,
    event.request.headers.get("x-forwarded-proto"),
  );
  event.locals.token = event.cookies.get(cookieName(https)) ?? null;

  const { pathname } = event.url;
  const reading = event.request.method === "GET";
  if (
    reading &&
    !event.locals.token &&
    event.route.id !== null &&
    pathname !== "/signin" &&
    !pathname.startsWith("/api/")
  ) {
    redirect(303, "/signin");
  }

  const response = await resolve(event);
  applySecurityHeaders(response.headers, https);
  return response;
};
