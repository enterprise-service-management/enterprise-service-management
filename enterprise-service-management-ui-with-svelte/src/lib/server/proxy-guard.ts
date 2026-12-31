export {
  allowedProxyPath,
  crossSiteRefusal,
  forwardedRequestHeaders,
  readBoundedBody,
  upstreamUrl,
} from "axa-sveltekit-bff";

/**
 * Puts the browser's address, as this server sees it, in `X-Forwarded-For`. The
 * service's address rules judge that, when it trusts this server as a proxy.
 * Nothing the browser says about its own address goes with it.
 */
export function forwardClientAddress(headers: Headers, address: string): void {
  headers.delete("x-real-ip");
  headers.delete("forwarded");
  headers.set("x-forwarded-for", address.replace(/^::ffff:(?=[\d.]+$)/i, ""));
}

/**
 * The single authenticated user-facing channel endpoint the portal may call.
 * External webhooks (`email`, `slack`, `teams`) remain blocked by `allowedProxyPath`.
 */
export function isAllowedChatHandoff(method: string, path: string): boolean {
  return (
    method.toUpperCase() === "POST" && path === "api/channels/chat/handoff"
  );
}
