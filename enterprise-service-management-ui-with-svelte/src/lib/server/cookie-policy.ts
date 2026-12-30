// ESM-prefixed adapter over `@axa/sveltekit-bff`'s parameterised cookie policy.

import {
  cookiePolicy as baseCookiePolicy,
  ignoredOptInReason as baseIgnoredOptInReason,
  localHttpCookies as baseLocalHttpCookies,
  type CookiePolicy,
  type CookiePolicySettings,
} from "@axa/sveltekit-bff";

export type { CookiePolicy };

export interface CookieSettings {
  ESM_ENV?: string;
  ESM_LOCAL_HTTP_COOKIES?: string;
}

const toSettings = (settings: CookieSettings): CookiePolicySettings => ({
  env: settings.ESM_ENV,
  localHttpCookies: settings.ESM_LOCAL_HTTP_COOKIES,
});

export function localHttpCookies(url: URL, settings: CookieSettings): boolean {
  return baseLocalHttpCookies(url, toSettings(settings));
}

export function ignoredOptInReason(
  url: URL,
  settings: CookieSettings,
): string | null {
  return baseIgnoredOptInReason(url, toSettings(settings), {
    envVarName: "ESM_ENV",
  });
}

export function cookiePolicy(url: URL, settings: CookieSettings): CookiePolicy {
  return baseCookiePolicy(url, toSettings(settings), {
    envVarName: "ESM_ENV",
  });
}
