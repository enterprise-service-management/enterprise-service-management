// The cookie policy for a request, from this server's settings via `@axa/sveltekit-bff/kit`.

import * as env from "$app/env/private";
import { createCookieHelpers } from "@axa/sveltekit-bff/kit";

const helpers = createCookieHelpers(
  () => ({
    env: env.ESM_ENV,
    localHttpCookies: env.ESM_LOCAL_HTTP_COOKIES,
  }),
  {
    envVarName: "ESM_ENV",
    optInVarName: "ESM_LOCAL_HTTP_COOKIES",
  },
);

export const cookiesFor = helpers.cookiesFor;
export const cookieOptions = helpers.cookieOptions;
