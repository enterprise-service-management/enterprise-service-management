// BFF reverse proxy: the browser calls this with its httpOnly cookie, and the
// server adds the bearer token. The browser never holds a token.

import type { RequestHandler } from "./$types";
import { createProxyHandler } from "axa-sveltekit-bff/kit";
import { bearerFor } from "#lib/server/bearer.js";
import { apiUrl } from "#lib/server/config.js";
import { isAllowedChatHandoff } from "#lib/server/proxy-guard.js";

const relayHeaders = [
  "content-type",
  "content-disposition",
  "x-content-type-options",
  "retry-after",
  "idempotent-replayed",
];

const proxy = createProxyHandler({
  apiUrl,
  bearerFor,
  relayHeaders,
});

// Narrow proxy for the authenticated portal conversational handoff endpoint;
// external channel webhooks (/api/channels/email, slack, teams) stay blocked.
const chatHandoffProxy = createProxyHandler({
  apiUrl,
  bearerFor,
  pathOptions: { allowedRoots: ["api"], blockedSecondSegments: [] },
});

export const GET = proxy;
export const POST: RequestHandler = (event) =>
  isAllowedChatHandoff(event.request.method, event.params.path ?? "")
    ? chatHandoffProxy(event)
    : proxy(event);
export const PUT = proxy;
export const PATCH = proxy;
export const DELETE = proxy;
