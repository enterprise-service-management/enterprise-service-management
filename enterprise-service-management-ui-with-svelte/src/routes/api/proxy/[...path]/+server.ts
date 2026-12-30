// BFF reverse proxy: the browser calls this with its httpOnly cookie, and the
// server adds the bearer token. The browser never holds a token.

import { createProxyHandler } from "@axa/sveltekit-bff/kit";
import { bearerFor } from "#lib/server/bearer.js";
import { apiUrl } from "#lib/server/config.js";

const proxy = createProxyHandler({
  apiUrl,
  bearerFor,
});

export const GET = proxy;
export const POST = proxy;
export const PUT = proxy;
export const PATCH = proxy;
export const DELETE = proxy;
