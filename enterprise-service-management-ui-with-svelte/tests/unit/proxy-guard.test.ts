import { describe, expect, it } from "vitest";
import {
  allowedProxyPath,
  crossSiteRefusal,
  forwardedRequestHeaders,
  readBoundedBody,
  upstreamUrl,
} from "../../src/lib/server/proxy-guard";
import { cleanToken } from "../../src/lib/server/session";

describe("proxy guard", () => {
  it("forwards only api/, and not channels or scim", () => {
    expect(allowedProxyPath("api/cases")).toBe(true);
    for (const path of [
      "api",
      "scim/v2/Users",
      "api/channels/email",
      "api/Channels/slack/command",
      "api/../scim/v2/Users",
      "api/./cases",
      "api//channels/email",
      "api\\..\\scim",
      "api/x\n",
      "_ping",
      "",
    ]) {
      expect(allowedProxyPath(path), path).toBe(false);
    }
  });
  it("encodes each segment again", () => {
    expect(upstreamUrl("http://a", "api/cases/x?y#z", "?q=1")).toBe(
      "http://a/api/cases/x%3Fy%23z?q=1",
    );
  });
  it("never forwards the browser's Authorization or cookie", () => {
    const out = forwardedRequestHeaders(
      new Headers({
        authorization: "Bearer evil",
        cookie: "a=b",
        origin: "http://x",
        "content-type": "application/json",
      }),
    );
    expect([...out.keys()]).toEqual(["content-type"]);
  });
  it("refuses cross-site writes", () => {
    const app = "https://app.test";
    expect(
      crossSiteRefusal(
        "POST",
        new Headers({ origin: "https://evil.test" }),
        app,
      ),
    ).not.toBeNull();
    expect(
      crossSiteRefusal(
        "PATCH",
        new Headers({ "sec-fetch-site": "cross-site" }),
        app,
      ),
    ).not.toBeNull();
    expect(
      crossSiteRefusal("POST", new Headers({ origin: app }), app),
    ).toBeNull();
    expect(
      crossSiteRefusal(
        "GET",
        new Headers({ origin: "https://evil.test" }),
        app,
      ),
    ).toBeNull();
  });
  it("bounds the body", async () => {
    const request = () =>
      new Request("http://x", { method: "POST", body: "12345" });
    expect(await readBoundedBody(request(), 4)).toBeNull();
    expect((await readBoundedBody(request(), 5))?.byteLength).toBe(5);
  });
  it("accepts only a header-safe token", () => {
    expect(cleanToken(" Bearer v4.public.abc \n")).toBe("v4.public.abc");
    expect(cleanToken("a b")).toBeNull();
    expect(cleanToken("x".repeat(4000))).toBeNull();
  });
});
