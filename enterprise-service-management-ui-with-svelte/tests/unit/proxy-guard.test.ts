import { describe, expect, it } from "vitest";
import { forwardClientAddress } from "../../src/lib/server/proxy-guard";
import {
  allowedProxyPath,
  crossSiteRefusal,
  forwardedRequestHeaders,
  isAllowedChatHandoff,
  readBoundedBody,
  upstreamUrl,
} from "../../src/lib/server/proxy-guard";

describe("proxy guard", () => {
  it("forwards only api/, and not channels or scim", () => {
    expect(allowedProxyPath("api/cases")).toBe(true);
    for (const path of [
      "api",
      "scim/v2/Users",
      "api/channels/email",
      "api/Channels/slack/command",
      "api/channels/teams/command",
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
  it("allows only POST api/channels/chat/handoff through the narrow handoff exception", () => {
    expect(isAllowedChatHandoff("POST", "api/channels/chat/handoff")).toBe(
      true,
    );
    expect(isAllowedChatHandoff("GET", "api/channels/chat/handoff")).toBe(
      false,
    );
    for (const path of [
      "api/channels/email",
      "api/channels/slack/command",
      "api/channels/teams/command",
      "api/Channels/chat/handoff",
      "api/channels/chat/handoff/extra",
      "api/channels/chat/../email",
    ]) {
      expect(isAllowedChatHandoff("POST", path), path).toBe(false);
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
});

describe("the client address sent to the service", () => {
  it("replaces whatever claimed to say it", () => {
    const headers = new Headers({
      "x-forwarded-for": "203.0.113.9, 198.51.100.1",
      "x-real-ip": "203.0.113.9",
      forwarded: "for=203.0.113.9",
      accept: "application/json",
    });
    forwardClientAddress(headers, "192.0.2.7");
    expect([...headers]).toEqual([
      ["accept", "application/json"],
      ["x-forwarded-for", "192.0.2.7"],
    ]);
  });

  it("writes an IPv4 address that arrived as IPv6 in its IPv4 form", () => {
    const headers = new Headers();
    forwardClientAddress(headers, "::ffff:192.0.2.7");
    expect(headers.get("x-forwarded-for")).toBe("192.0.2.7");
    forwardClientAddress(headers, "2001:db8::1");
    expect(headers.get("x-forwarded-for")).toBe("2001:db8::1");
  });
});
