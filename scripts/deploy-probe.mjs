// Stands in for an OpenID Connect provider on the loopback of the service or the web UI, the one address
// where the service accepts plain http. Run by scripts/test-deploy, in one of three modes (PROBE_MODE):
//   api       (default) calls the service with a token it signed
//   provider  only serves the provider's documents, until it is removed
//   signin    signs in through the web UI, as a browser behind a proxy would, and calls the service through it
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

const access = () => sign({ sub: "probe", aud: env.PROBE_AUDIENCE, ...JSON.parse(env.PROBE_CLAIMS) });
let nonce;

const documents = {
  "/.well-known/openid-configuration": {
    issuer,
    jwks_uri: `${issuer}/jwks`,
    authorization_endpoint: `${issuer}/authorize`,
    token_endpoint: `${issuer}/token`,
  },
  "/jwks": { keys: [{ ...jwk, kid: "probe", alg: "RS256", use: "sig" }] },
};
const provider = http.createServer((req, res) => {
  const path = new URL(req.url, issuer).pathname;
  const found =
    path === "/token" && req.method === "POST"
      ? {
          token_type: "Bearer",
          expires_in: 300,
          access_token: access(),
          id_token: sign({ sub: "probe", aud: env.PROBE_CLIENT_ID, nonce }),
        }
      : documents[path];
  res.writeHead(found ? 200 : 404, { "content-type": "application/json" });
  res.end(JSON.stringify(found ?? {}));
});
await new Promise((done) => provider.listen(9000, "127.0.0.1", done));
console.log("provider listening");

function expect(what, got, wanted) {
  console.log(`${what}: ${got}`);
  if (got !== wanted) {
    console.error(`FAIL: ${what} answered ${got}, not ${wanted}`);
    process.exit(1);
  }
}

async function signin() {
  const cookies = new Map();
  const browse = async (path) => {
    const res = await fetch(`http://127.0.0.1:3000${path}`, {
      redirect: "manual",
      headers: {
        // What the TLS proxy in front of the web UI sends.
        "x-forwarded-proto": "https",
        "x-forwarded-for": "203.0.113.7",
        cookie: [...cookies].map(([name, value]) => `${name}=${value}`).join("; "),
      },
    });
    for (const line of res.headers.getSetCookie()) {
      const [name, value] = line.split(";")[0].split("=");
      cookies.set(name, value);
    }
    return res;
  };
  const start = await browse("/signin/oidc");
  const to = new URL(start.headers.get("location") ?? "/nowhere", env.PROBE_ORIGIN);
  expect("sign-in goes to", to.origin + to.pathname, `${issuer}/authorize`);
  expect("client_id", to.searchParams.get("client_id"), env.PROBE_CLIENT_ID);
  expect("redirect_uri", to.searchParams.get("redirect_uri"), `${env.PROBE_ORIGIN}/signin/oidc/callback`);
  nonce = to.searchParams.get("nonce");
  const back = await browse(`/signin/oidc/callback?code=probe&state=${to.searchParams.get("state")}`);
  expect("callback returns to", back.headers.get("location"), "/");
  const me = await browse("/api/proxy/api/me");
  if (!me.ok) console.log(await me.text());
  expect("GET /api/proxy/api/me", me.status, 200);
}

if (env.PROBE_MODE === "provider") await new Promise(() => {});
if (env.PROBE_MODE === "signin") {
  await signin();
  process.exit(0);
}

const token = access();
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
if (env.PROBE_ME) {
  const me = await (await fetch("http://127.0.0.1:1241/api/me", { headers: { authorization: `Bearer ${token}` } })).json();
  expect("tenant, departments, admin", JSON.stringify([me.tenant, me.departments, me.admin]), env.PROBE_ME);
}
expect("POST /api/departments", await call("POST", "/api/departments", { key: "it", name: "IT" }), 200);
expect(
  "POST /api/webhooks",
  await call("POST", "/api/webhooks", { url: "https://example.org/hook", events: ["case.created"] }),
  200,
);
process.exit(0);
