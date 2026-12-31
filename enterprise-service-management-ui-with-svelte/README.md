# Enterprise Service Management: web UI

SvelteKit 3 and Svelte 5 front-end for the
[service](../enterprise-service-management-service-with-rust). It has a service portal with an assistant, a
catalogue with dynamic request forms, cases, tasks and approvals, knowledge, insight, document field extraction,
administration (departments, a no-code workflow builder, catalogue items, SLA policies) and the audit log.

**Language:** this first version is English only (`en-001`). There is no translation layer yet.

## Run

Needs Node 26 and pnpm (version in `package.json`).

```bash
pnpm install
ESM_API_URL=http://localhost:1241 pnpm dev     # http://localhost:5173
```

## Sign in

The same way as Project Portfolio Management; the browser never holds a token. Settings: [`.env.example`](.env.example).

**Emailed link (default).** Run the family's authentication service with this app's origin in
`AUTH_ALLOWED_FRONTENDS` and `FRONTEND_URL`, and give the ESM service
`ESM_PASETO_KEYS_URL=<auth>/.well-known/paseto-keys`. In development that service writes each link to its log.
Give each person attributes there, for example:

```sh
authentication-service-cli task user_attributes email:ada@example.org op:set key:tenant values:demo
authentication-service-cli task user_attributes email:ada@example.org op:set key:access values:write,admin
authentication-service-cli task user_attributes email:ada@example.org op:set key:dept values:hr,it
```

Attributes are copied into the session at sign-in, so sign in again after changing them.

**OpenID Connect.** Set `PUBLIC_OIDC_DIRECT_ENABLED=true`, `OIDC_ISSUER` and `OIDC_CLIENT_ID`, register
`<this app>/signin/oidc/callback` as a redirect address, and give the service the same provider, for example
(Keycloak):

```sh
ESM_OIDC_ISSUER=https://keycloak.example.com/realms/esm
ESM_OIDC_AUDIENCES=esm
ESM_OIDC_ROLES_CLAIM=realm_access.roles
ESM_OIDC_ROLE_MAP='{"demo-hr": {"tenant": ["demo"], "access": ["write"], "dept": ["hr"]}}'
```

Sessions for this route live in the UI process: run one replica, or make the load balancer sticky.

## The browser's address

The service's admin IP allow-list judges the caller's address. The browser never reaches the service: the proxy
here sends the address it sees in `X-Forwarded-For`, and drops whatever the browser claimed. Set both ends:

- **This server.** With nothing in front, leave `ADDRESS_HEADER` unset: the socket's address is used. Behind a
  reverse proxy or load balancer set `ADDRESS_HEADER=x-forwarded-for` and `XFF_DEPTH` to the number of proxies you
  run in front (`1` for one), or every user appears to be the proxy. Set it only if the proxy always writes the
  header and nothing can reach this server except through it; a request without it gets a 500 from `/api/proxy`.
- **The service.** Put this server's address (or network) in the service's `TRUSTED_PROXIES`, or it ignores the
  header and judges this server instead.

## Checks

```bash
pnpm run lint && pnpm run check && pnpm test && pnpm run build
PW_PORT=4193 pnpm run test:e2e   # builds, then runs against a stub service on PW_PORT+1
```

The browser tests need Chromium for Playwright (`pnpm exec playwright install chromium`). They use stand-ins, not the
real services.

## Deploy

`Containerfile` (Podman, build context this directory). Set `ESM_API_URL`. Behind a TLS proxy send
`x-forwarded-proto: https`; `container-server.mjs` assumes `http` without it.
