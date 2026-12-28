import { defineEnvVars } from "@sveltejs/kit/env";

export const variables = defineEnvVars({
  ESM_API_URL: { schema: (input) => input ?? "" },
  AUTH_API_URL: { schema: (input) => input ?? "" },
  ESM_ENV: { schema: (input) => input ?? "" },
  ESM_LOCAL_HTTP_COOKIES: { schema: (input) => input ?? "" },
  OIDC_ISSUER: { schema: (input) => input ?? "" },
  OIDC_CLIENT_ID: { schema: (input) => input ?? "" },
  OIDC_CLIENT_SECRET: { schema: (input) => input ?? "" },
  OIDC_CLIENT_SECRET_FILE: { schema: (input) => input ?? "" },
  OIDC_SCOPES: { schema: (input) => input ?? "" },
  OIDC_TENANT_ID: { schema: (input) => input ?? "" },
  OIDC_IDP_HINT: { schema: (input) => input ?? "" },
  OIDC_REDIRECT_URI: { schema: (input) => input ?? "" },
  OIDC_SESSION_HOURS: { schema: (input) => input ?? "" },
  OIDC_IDLE_MINUTES: { schema: (input) => input ?? "" },
  OIDC_END_SESSION: { schema: (input) => input ?? "" },
  PUBLIC_OIDC_SIGNIN_ENABLED: { public: true, schema: (input) => input ?? "" },
  PUBLIC_OIDC_DIRECT_ENABLED: { public: true, schema: (input) => input ?? "" },
  PUBLIC_OIDC_DIRECT_PROVIDER: { public: true, schema: (input) => input ?? "" },
});
