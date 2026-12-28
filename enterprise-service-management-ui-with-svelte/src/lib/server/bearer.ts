// The one place a request's sign-in becomes the bearer token sent to the API.
import { exchangeToken } from "./auth";
import { oidcConfig } from "./config";
import { accessTokenFor, providerMetadata } from "./oidc-session";
import { sessions } from "./session-store-instance";

/**
 * The token for this request, or `null` when the session has ended. Throws when the
 * authentication service, the provider or the session store cannot say for now.
 */
export async function bearerFor(
  locals: App.Locals,
  fetchFn: typeof fetch,
): Promise<string | null> {
  if (locals.sessionId)
    return exchangeToken(fetchFn, locals.sessionId, locals.csrf);
  if (locals.oidcUnavailable) throw new Error("the session store is away");
  const cfg = oidcConfig();
  if (!locals.oidc || !cfg) return null;
  return accessTokenFor(sessions(), locals.oidc, {
    fetchFn,
    cfg,
    meta: () => providerMetadata(fetchFn, cfg.issuer),
  });
}

export const signedIn = (locals: App.Locals): boolean =>
  !!(locals.sessionId || locals.oidc || locals.oidcUnavailable);
