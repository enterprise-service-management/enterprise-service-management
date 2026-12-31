## 7. Non-functional requirements

- **7.1 Multi-tenancy.** PostgreSQL row-level security, forced, on every tenant table; every request's statements run
  as the role `esm_app` with the tenant set for the transaction.
- **7.2 Access control.** Every route needs a bearer token except health and three that verify their own
  signature instead: the Slack command (`/api/channels/slack/command`), the Microsoft Teams command
  (`/api/channels/teams/command`) and federation's inbound delivery (`/api/federation/inbound`). There is no switch to turn authentication off. The attributes are `tenant` (exactly one),
  `dept` (the departments the caller works in), `access` (`write` is needed to change anything; `admin` also
  configures) and `svc`. A token is one of:
  - a PASETO v4.public token of the shared authentication service (issuer `authentication-service`, audience
    `main-x-service`; `ESM_TOKEN_ISSUER`, `ESM_TOKEN_AUDIENCE`). Attributes are the user's, assigned there.
    Keys come from `ESM_PASETO_KEYS_URL` (polled for rotation) or `ESM_PASETO_KEYS`.
  - an access token of the deployment's OpenID Connect provider (`ESM_OIDC_ISSUER`, `ESM_OIDC_AUDIENCES`, signed
    by its published keys, never symmetric). Attributes come **only** from `ESM_OIDC_ROLE_MAP` applied to the
    roles at `ESM_OIDC_ROLES_CLAIM` (default `roles`); a tenant or attribute the token itself claims counts for
    nothing. An unverified email is refused unless `ESM_OIDC_REQUIRE_VERIFIED_EMAIL=false`.

  With neither configured, or either invalid, the service does not start.

- **7.2a Sign-on in the web UI**, as in Project Portfolio Management. The browser never holds a token.
  - Default: an emailed, single-use link from the shared authentication service. The UI's server keeps the session
    id and its CSRF token in `httpOnly` cookies and exchanges them for a short-lived token on each request.
  - Optional (`PUBLIC_OIDC_SIGNIN_ENABLED`): single sign-on federated by that same service.
  - Optional (`PUBLIC_OIDC_DIRECT_ENABLED`): the UI's server signs people in against an OpenID Connect provider
    (authorization code with PKCE), keeps the tokens in its own memory, refreshes them, and ends the session after
    30 idle minutes or 8 hours (`OIDC_IDLE_MINUTES`, `OIDC_SESSION_HOURS`).
  - Signing out ends the session at the authentication service; with `OIDC_END_SESSION=true`, at the provider too.
    With the `offline_access` scope (a default), a provider may keep its offline session after sign-out.

  | Caller | Sees of a case |
  | --- | --- |
  | Agent of the owning department | Everything; may work it |
  | Requester | Everything but internal comments; may comment, cancel, reopen, close |
  | Administrator, department not restricted | Everything, read only |
  | Agent of a task's department | If restricted: heading and own tasks. Otherwise everything, read only |
  | Anyone else | `404`: the case does not exist |

- **7.3 Provisioning.** A user deactivated through SCIM is refused although their token is still valid. The token's
  subject is compared with `userName` and `externalId`, its email with `userName`, and, for a provider's token, the
  claim named by `ESM_OIDC_USER_CLAIM` (default `oid`, Microsoft Entra ID's object id) with `externalId`. When a
  tenant has provisioned users and a provider's sign-in matches none of them, the service logs a warning, once per
  person for each run.
- **7.4 Availability.** The service keeps no state outside PostgreSQL, so replicas may be added. Jobs are safe to run
  on every replica. Delivery of events is at least once.
- **7.4a Recovery.** Back up a whole service database, including every tenant, the migration
  history, grants and durable retry records. Omit transient rate counts. Publish a checksum
  on success, refuse to overwrite an archive and restore only to a newly created database.
  Check the archive before creating the target. Keep recovered data isolated from jobs and
  traffic until access, erasures, holds and pending deliveries have been reconciled.
  See the [operator guide](../RECOVERY.md). Recovery objectives remain open (§16).
- **7.5 Security.** Webhook delivery refuses private, loopback and metadata addresses. Request bodies are at most 2 MB.
- **7.5a Rate limits.** Within a provisioned tenant, each authenticated subject shares one
  read allowance and one write allowance across service replicas. Each 60-second window begins
  with the first request of its kind. Defaults are 600 reads and 120 writes. GET and HEAD count
  as reads. Replays and requests rejected by handlers count. Health probes,
  failed authentication and tenant bootstrap are outside these limits. A refusal returns 429
  and a Retry-After delay in seconds. Audit the first refusal per window.
  The signed endpoints without a subject (Slack and Teams commands, federation inbound) share an allowance per client
  address (`ESM_SIGNED_REQUESTS_PER_MINUTE`, default 600), counted before the signature is checked, in memory on each
  replica; a refusal returns 429 with Retry-After and is not audited. Behind a proxy, set `TRUSTED_PROXIES`, or every
  caller shares the proxy's allowance.
- **7.5b Service image.** The image runs as a non-root user and carries the system's certificate authorities, so
  that it starts with a key URL or an OpenID Connect issuer and can make its outbound HTTPS requests. Every
  deployment declares its own health check, because Podman's default image format drops the image's.
- **7.5c Deployment kits.** Each kit in `deploy/` gives the service only settings it reads. The database connection
  uses TLS; migrations run with the owner; the service itself logs in as a separate role that is subject to
  row-level security. The service listens on 1241, gets `ESM_SECRET_KEY`, and is told the web UI's address in
  `TRUSTED_PROXIES` (in Helm, the operator sets it). Each kit gives the web UI only settings it reads, including
  `ADDRESS_HEADER` and `XFF_DEPTH` for the TLS proxy in front of it.
  The kits can name the claim SCIM's `externalId` holds (`ESM_OIDC_USER_CLAIM`, §7.3), and say that production
  needs the secret key. The UI image runs as a numbered non-root user. The settings in
  `deploy/identity/` are ones the service and the web UI read, and accept the tokens that provider issues.
- **7.5d Settings.** Every environment setting the service reads is described in the README.
- **7.6 Accessibility.** The UI targets WCAG 2.2 AA; see its spec for what is checked.
