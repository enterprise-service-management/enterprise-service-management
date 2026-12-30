export {
  allowedProxyPath,
  crossSiteRefusal,
  forwardedRequestHeaders,
  readBoundedBody,
  upstreamUrl,
} from "axa-sveltekit-bff";

/**
 * The single authenticated user-facing channel endpoint the portal may call.
 * External webhooks (`email`, `slack`, `teams`) remain blocked by `allowedProxyPath`.
 */
export function isAllowedChatHandoff(method: string, path: string): boolean {
  return (
    method.toUpperCase() === "POST" && path === "api/channels/chat/handoff"
  );
}
