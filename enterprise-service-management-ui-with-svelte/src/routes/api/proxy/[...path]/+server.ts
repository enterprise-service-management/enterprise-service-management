// BFF reverse proxy: the browser calls this with its httpOnly cookie, and the
// server adds the bearer token. The browser never holds a token.

import type { RequestHandler } from "./$types";
import { json, type RequestEvent } from "@sveltejs/kit";
import { createProxyHandler } from "axa-sveltekit-bff/kit";
import { bearerFor } from "#lib/server/bearer.js";
import { apiUrl } from "#lib/server/config.js";
import {
  forwardClientAddress,
  isAllowedChatHandoff,
} from "#lib/server/proxy-guard.js";

const relayHeaders = [
  "content-type",
  "content-disposition",
  "x-content-type-options",
  "retry-after",
  "idempotent-replayed",
];

// The service judges the caller's address (its admin allow-list), so it is told
// the browser's, as this server sees it: from the socket, or from the header
// that ADDRESS_HEADER and XFF_DEPTH name when a proxy stands in front.
const forward = (
  event: RequestEvent,
  pathOptions?: Parameters<typeof createProxyHandler>[0]["pathOptions"],
): Response | Promise<Response> => {
  let address: string;
  try {
    address = event.getClientAddress();
  } catch (e) {
    // Without it the service would judge this server's address instead.
    console.error(`no client address: ${(e as Error).message}`);
    return json(
      {
        status: 500,
        detail: "the server is not set up to tell the caller's address",
      },
      {
        status: 500,
        headers: {
          "content-type": "application/problem+json",
          "cache-control": "no-store",
        },
      },
    );
  }
  return createProxyHandler({
    apiUrl,
    bearerFor,
    relayHeaders,
    pathOptions,
    upstreamFetch: (url, init) => {
      forwardClientAddress(init!.headers as Headers, address);
      return globalThis.fetch(url, init);
    },
  })(event);
};

// Narrow proxy for the authenticated portal conversational handoff endpoint;
// external channel webhooks (/api/channels/email, slack, teams) stay blocked.
const chatHandoffPaths = {
  allowedRoots: ["api"],
  blockedSecondSegments: [],
};

export const GET: RequestHandler = (event) => forward(event);
export const POST: RequestHandler = (event) =>
  isAllowedChatHandoff(event.request.method, event.params.path ?? "")
    ? forward(event, chatHandoffPaths)
    : forward(event);
export const PUT = GET;
export const PATCH = GET;
export const DELETE = GET;
