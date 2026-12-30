// BFF server-side calls to the authentication service, backed by `@axa/sveltekit-bff`.

import { AuthUnavailable, createAuthClient } from "@axa/sveltekit-bff";
import { authApiUrl } from "./config";

export { AuthUnavailable };

export const authClient = createAuthClient(authApiUrl);

export const verifyMagicLink = authClient.verifyMagicLink;
export const requestMagicLink = authClient.requestMagicLink;
export const exchangeToken = authClient.exchangeToken;
export const signout = authClient.signout;
export const oidcLoginUrl = authClient.oidcLoginUrl;
