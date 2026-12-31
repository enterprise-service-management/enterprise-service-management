// Stands in for an OpenID Connect provider on the service's own loopback, the one address where the
// service accepts plain http, then calls the service with a token it signed. Run by scripts/test-deploy.
import crypto from "node:crypto";
import http from "node:http";

const issuer = "http://127.0.0.1:9000";
const env = process.env;
const privateKey = crypto.createPrivateKey(env.PROBE_KEY);
const jwk = crypto.createPublicKey(privateKey).export({ format: "jwk" });
const b64 = (value) => Buffer.from(JSON.stringify(value)).toString("base64url");

function sign(claims) {
  const now = Math.floor(Date.now() / 1000);
  const body = `${b64({ alg: "RS256", kid: "probe" })}.${b64({ iss: issuer, iat: now, exp: now + 300, ...claims })}`;
  return `${body}.${crypto.sign("sha256", Buffer.from(body), privateKey).toString("base64url")}`;
}

const documents = {
  "/.well-known/openid-configuration": { issuer, jwks_uri: `${issuer}/jwks` },
  "/jwks": { keys: [{ ...jwk, kid: "probe", alg: "RS256", use: "sig" }] },
};
const provider = http.createServer((req, res) => {
  const found = documents[new URL(req.url, issuer).pathname];
  res.writeHead(found ? 200 : 404, { "content-type": "application/json" });
  res.end(JSON.stringify(found ?? {}));
});
await new Promise((done) => provider.listen(9000, "127.0.0.1", done));

function expect(what, got, wanted) {
  console.log(`${what}: ${got}`);
  if (got !== wanted) {
    console.error(`FAIL: ${what} answered ${got}, not ${wanted}`);
    process.exit(1);
  }
}

const token = sign({ sub: "probe", aud: env.PROBE_AUDIENCE, ...JSON.parse(env.PROBE_CLAIMS) });
const call = async (method, path, body) => {
  const res = await fetch(`http://127.0.0.1:1241${path}`, {
    method,
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: body && JSON.stringify(body),
  });
  if (!res.ok) console.log(await res.text());
  return res.status;
};

// A new tenant and a stored signing secret: the database role, its grants and ESM_SECRET_KEY.
expect("GET /api/me", await call("GET", "/api/me"), 200);
expect("POST /api/departments", await call("POST", "/api/departments", { key: "it", name: "IT" }), 200);
expect(
  "POST /api/webhooks",
  await call("POST", "/api/webhooks", { url: "https://example.org/hook", events: ["case.created"] }),
  200,
);
process.exit(0);
