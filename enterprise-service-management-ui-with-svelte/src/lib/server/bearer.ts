// The one place a request's sign-in becomes the bearer token sent to the API.

import { createBearerResolver } from "@axa/sveltekit-bff/kit";
import { authClient } from "./auth";
import { oidcConfig } from "./config";
import { sessions } from "./session-store-instance";

const resolver = createBearerResolver({
  auth: authClient,
  oidcConfig,
  sessions,
});

export const bearerFor = resolver.bearerFor;
export const signedIn = resolver.signedIn;
