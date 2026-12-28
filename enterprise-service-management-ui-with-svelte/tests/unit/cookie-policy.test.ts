// RE-32 (UI spec §6.15): the local-HTTP cookie exception is an explicit opt-in and never a default.
import { describe, expect, it } from "vitest";
import {
  cookiePolicy,
  ignoredOptInReason,
  localHttpCookies,
  type CookieSettings,
} from "../../src/lib/server/cookie-policy";

const LOCAL: CookieSettings = {
  ESM_ENV: "local",
  ESM_LOCAL_HTTP_COOKIES: "true",
};
const secureNames = {
  secure: true,
  session: "__Host-mxi_session",
  csrf: "__Host-mxi_csrf",
  oidc: "__Host-mxi_oidc",
  oidcTx: "__Host-mxi_oidc_tx",
  relaxed: false,
};

describe("the cookies stay secure unless all three agree", () => {
  const cases: [string, string, CookieSettings][] = [
    ["nothing set", "http://localhost:5173", {}],
    [
      "environment unset, opt-in set",
      "http://localhost:5173",
      { ESM_LOCAL_HTTP_COOKIES: "true" },
    ],
    [
      "environment empty",
      "http://localhost:5173",
      { ESM_ENV: "", ESM_LOCAL_HTTP_COOKIES: "true" },
    ],
    [
      "production",
      "http://localhost:5173",
      { ESM_ENV: "production", ESM_LOCAL_HTTP_COOKIES: "true" },
    ],
    [
      "a staging name",
      "http://localhost:5173",
      { ESM_ENV: "staging", ESM_LOCAL_HTTP_COOKIES: "true" },
    ],
    ["local without the opt-in", "http://localhost:5173", { ESM_ENV: "local" }],
    [
      "local, opt-in false",
      "http://localhost:5173",
      { ESM_ENV: "local", ESM_LOCAL_HTTP_COOKIES: "false" },
    ],
    [
      "local, opt-in not exactly true",
      "http://localhost:5173",
      { ESM_ENV: "local", ESM_LOCAL_HTTP_COOKIES: "1" },
    ],
    ["an https loopback origin", "https://localhost:5173", LOCAL],
    ["a non-loopback host over http", "http://example.org:5173", LOCAL],
    [
      "a host that only starts with localhost",
      "http://localhost.example.org",
      LOCAL,
    ],
    ["a private-network address", "http://192.168.1.20:5173", LOCAL],
  ];
  for (const [name, origin, settings] of cases) {
    it(name, () => {
      expect(localHttpCookies(new URL(origin), settings)).toBe(false);
      expect(cookiePolicy(new URL(origin), settings)).toEqual(secureNames);
    });
  }
});

describe("the one exception", () => {
  it("relaxes Secure and the prefix, and puts the port in each name", () => {
    expect(cookiePolicy(new URL("http://localhost:5173"), LOCAL)).toEqual({
      secure: false,
      session: "mxi_session_5173",
      csrf: "mxi_csrf_5173",
      oidc: "mxi_oidc_5173",
      oidcTx: "mxi_oidc_tx_5173",
      relaxed: true,
    });
  });
  it("accepts 127.0.0.1 and [::1], and the setting in any case", () => {
    const loose = { ESM_ENV: " Local ", ESM_LOCAL_HTTP_COOKIES: "TRUE" };
    for (const o of ["http://127.0.0.1:4173", "http://[::1]:4173"]) {
      expect(cookiePolicy(new URL(o), loose).secure).toBe(false);
    }
  });
  it("two ports get two sets of names, so two local apps do not share a cookie", () => {
    const a = cookiePolicy(new URL("http://localhost:5173"), LOCAL);
    const b = cookiePolicy(new URL("http://localhost:4173"), LOCAL);
    expect(a.session).not.toBe(b.session);
  });
});

describe("an ignored opt-in is said so", () => {
  it("names the cause", () => {
    expect(
      ignoredOptInReason(new URL("http://localhost:5173"), {
        ESM_LOCAL_HTTP_COOKIES: "true",
      }),
    ).toMatch(/ESM_ENV/);
    expect(
      ignoredOptInReason(new URL("https://app.example.org"), LOCAL),
    ).toMatch(/loopback/);
  });
  it("is silent when the opt-in is not set or is in force", () => {
    expect(
      ignoredOptInReason(new URL("https://app.example.org"), {}),
    ).toBeNull();
    expect(
      ignoredOptInReason(new URL("http://localhost:5173"), LOCAL),
    ).toBeNull();
  });
});
