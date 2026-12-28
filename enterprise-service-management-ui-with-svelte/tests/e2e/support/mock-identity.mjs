// Stand-ins for the authentication service (magic link, session, token) and for an
// OpenID Connect provider under /idp. The "tokens" they hand out are the mock API's.
import { createSign, generateKeyPairSync, randomUUID } from "node:crypto";

const people = {
  "ada@example.org": "admin-token",
  "sam@example.org": "staff-token",
  "nobody@example.org": "unknown-token",
};

export function identity(base) {
  const links = new Map(); // link token -> API token, single use
  const sessions = new Map(); // session id -> API token
  const csrf = new Map(); // session id -> CSRF token
  const codes = new Map(); // code -> nonce
  const state = { last: null, revoked: 0, providerSignOuts: 0 };
  const { publicKey, privateKey } = generateKeyPairSync("rsa", {
    modulusLength: 2048,
  });
  const jwk = {
    ...publicKey.export({ format: "jwk" }),
    kid: "k1",
    use: "sig",
  };
  const b64 = (v) => Buffer.from(JSON.stringify(v)).toString("base64url");
  const idToken = (nonce) => {
    const now = Math.floor(Date.now() / 1000);
    const claims = {
      iss: `${base}/idp`,
      aud: "esm-ui",
      sub: "ada",
      name: "Ada",
      nonce,
      iat: now,
      exp: now + 300,
    };
    const body = `${b64({ alg: "RS256", kid: "k1" })}.${b64(claims)}`;
    const signature = createSign("RSA-SHA256")
      .update(body)
      .sign(privateKey, "base64url");
    return `${body}.${signature}`;
  };
  const to = (res, location) => {
    res.writeHead(302, { location });
    res.end();
  };
  const session = (req) =>
    /__Host-mxi_session=([^;]+)/.exec(req.headers.cookie ?? "")?.[1];

  return {
    handle(req, res, url, text, send) {
      const path = url.pathname;
      if (path === "/__identity") return (send(200, state), true);
      if (path === "/api/auth/magic-link" && req.method === "POST") {
        const { email, return_url } = JSON.parse(text);
        const link = randomUUID();
        if (people[email]) links.set(link, people[email]);
        state.last = { email, return_url, link };
        return (send(200, {}), true);
      }
      if (path.startsWith("/api/auth/magic-link/")) {
        const link = path.split("/").pop();
        const token = links.get(link);
        links.delete(link);
        if (!token) return (send(401, {}), true);
        const sid = randomUUID();
        sessions.set(sid, token);
        csrf.set(sid, randomUUID());
        res.setHeader("set-cookie", [
          `__Host-mxi_session=${sid}; Path=/; Secure; HttpOnly`,
          `__Host-mxi_csrf=${csrf.get(sid)}; Path=/; Secure`,
        ]);
        return (send(200, {}), true);
      }
      if (path === "/api/auth/token") {
        const sid = session(req);
        const token = sessions.get(sid);
        // As the real service does for a session that has a CSRF token.
        if (token && req.headers["x-csrf-token"] !== csrf.get(sid))
          return (send(403, {}), true);
        return (send(token ? 200 : 401, token ? { token } : {}), true);
      }
      if (path === "/api/auth/signout") {
        state.revoked += 1;
        const token = (req.headers.authorization ?? "").replace("Bearer ", "");
        for (const [sid, t] of sessions) if (t === token) sessions.delete(sid);
        return (send(200, {}), true);
      }
      if (path === "/idp/.well-known/openid-configuration") {
        send(200, {
          issuer: `${base}/idp`,
          authorization_endpoint: `${base}/idp/authorize`,
          token_endpoint: `${base}/idp/token`,
          jwks_uri: `${base}/idp/keys`,
          end_session_endpoint: `${base}/idp/logout`,
        });
        return true;
      }
      if (path === "/idp/keys") return (send(200, { keys: [jwk] }), true);
      if (path === "/idp/authorize") {
        const code = randomUUID();
        codes.set(code, url.searchParams.get("nonce"));
        const back = new URL(url.searchParams.get("redirect_uri"));
        back.searchParams.set("code", code);
        back.searchParams.set("state", url.searchParams.get("state"));
        return (to(res, back.href), true);
      }
      if (path === "/idp/token") {
        const form = new URLSearchParams(text);
        const nonce = codes.get(form.get("code"));
        codes.delete(form.get("code"));
        if (!nonce || !form.get("code_verifier")) return (send(400, {}), true);
        send(200, {
          access_token: "admin-token",
          id_token: idToken(nonce),
          expires_in: 3600,
        });
        return true;
      }
      if (path === "/idp/logout") {
        state.providerSignOuts += 1;
        return (
          to(res, url.searchParams.get("post_logout_redirect_uri")),
          true
        );
      }
      return false;
    },
  };
}
