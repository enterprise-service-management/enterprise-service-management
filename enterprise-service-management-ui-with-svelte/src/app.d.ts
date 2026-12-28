import type { OidcSession } from "#lib/server/oidc-session.js";

declare global {
  namespace App {
    interface Locals {
      /** The authentication service's session id, from the httpOnly cookie. */
      sessionId: string | null;
      csrf: string | null;
      /** A direct OpenID Connect session. */
      oidc: OidcSession | null;
      oidcUnavailable?: boolean;
    }
    interface PageData {
      title?: string;
    }
  }
}

export {};
