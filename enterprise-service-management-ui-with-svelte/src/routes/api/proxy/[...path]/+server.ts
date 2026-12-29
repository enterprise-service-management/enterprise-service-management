// BFF reverse proxy: the browser calls this with its httpOnly cookie, and the
// server adds the bearer token. The browser never holds a token.

import type { RequestHandler } from "./$types";
import { bearerFor } from "#lib/server/bearer.js";
import { apiUrl } from "#lib/server/config.js";
import {
  allowedProxyPath,
  crossSiteRefusal,
  forwardedRequestHeaders,
  readBoundedBody,
  upstreamUrl,
} from "#lib/server/proxy-guard.js";

const MAX_BODY_BYTES = 2 * 1024 * 1024;
const TIMEOUT_MS = 30_000;

function problem(status: number, detail: string): Response {
  return new Response(JSON.stringify({ status, detail }), {
    status,
    headers: {
      "content-type": "application/problem+json",
      "cache-control": "no-store",
    },
  });
}

const proxy: RequestHandler = async ({
  request,
  params,
  url,
  locals,
  fetch,
}) => {
  const refusal = crossSiteRefusal(request.method, request.headers, url.origin);
  if (refusal) return problem(403, refusal);
  if (!allowedProxyPath(params.path)) return problem(404, "unknown API path");

  let token: string | null;
  try {
    token = await bearerFor(locals, fetch);
  } catch (e) {
    // Not a 401: that would say the person is signed out, and they are not.
    console.error(`no token for a request: ${(e as Error).message}`);
    return problem(
      503,
      "your sign-in could not be checked just now; try again",
    );
  }
  if (!token) return problem(401, "authentication required");

  const headers = forwardedRequestHeaders(request.headers);
  headers.set("authorization", `Bearer ${token}`);

  const init: RequestInit = {
    method: request.method,
    headers,
    redirect: "manual",
    signal: AbortSignal.timeout(TIMEOUT_MS),
  };
  if (request.method !== "GET" && request.method !== "HEAD") {
    const body = await readBoundedBody(request, MAX_BODY_BYTES);
    if (body === null) return problem(413, "request body exceeds the limit");
    init.body = body;
  }

  let upstream: Response;
  try {
    // Not the event's `fetch`, which would add the app's Origin and cookies.
    upstream = await globalThis.fetch(
      upstreamUrl(apiUrl(), params.path, url.search),
      init,
    );
  } catch {
    return problem(502, "the service could not be reached");
  }
  const relayed = new Headers({ "cache-control": "no-store" });
  for (const name of ["content-type", "retry-after", "idempotent-replayed"]) {
    const value = upstream.headers.get(name);
    if (value) relayed.set(name, value);
  }
  return new Response(upstream.body, {
    status: upstream.status,
    headers: relayed,
  });
};

export const GET = proxy;
export const POST = proxy;
export const PUT = proxy;
export const PATCH = proxy;
export const DELETE = proxy;
