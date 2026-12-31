## 11. Testing strategy

- Domain rules: unit tests, no database.
- Service: end-to-end tests through the real router with real signed tokens, each on its own database
  (`axa-test`), `#[ignore]`d without `AXA_TEST_DB_URL`; run with `compose.test.yaml`.
- OpenAPI tests compare documented operations with the actual route table in both directions,
  check local references, parameters, authentication and response definitions, and exercise
  delivery of the checked-in JSON through the guarded service. A PostgreSQL test runs the
  documented examples from department setup through request approval.
- Outbound HTTP (Microsoft Graph, the AI provider, webhooks) is tested by running the production code
  with a client allowed to reach a stand-in server on loopback. There is no test-only copy of the client code.
- A test that a private address is refused points the production client at a receiver that is listening,
  over a scheme that client allows, so that it fails if the address check is gone.
- Traffic tests use two routers sharing PostgreSQL, simultaneous request retries, expired key
  reuse during cleanup, changed permissions and case erasure. Chromium simulates a lost response.
- Case association tests exercise both ends of a link, asset registration and editing, ownership,
  tenant isolation, duplicate tags, holds, simultaneous removals, duplicate additions and the audit
  chain. Browser tests check confirmation, editing and the controls shown to agents and administrators.
- Email tests submit MIME through the router and simulate gateway delivery, lease expiry and acknowledgement.
- UI: vitest for pure logic and the sign-on code; Playwright with axe against stand-ins for the service, the
  authentication service and an OpenID Connect provider.
- By hand, 2026-12-28: magic link against the real authentication service, and direct sign-in against Keycloak
  26.8. Not automated.
- The recovery drill archives two synthetic tenants with PostgreSQL 19 and restores to a
  separate database. It checks refusal of overwrites and corruption, restored audit chains,
  tenant isolation, retry receipts, empty rate windows and new writes through the service.
- By hand, 2026-12-29: restored an empty migrated database to a fresh PostgreSQL 19 cluster
  in a local Podman container. Checked refusal without the application role, restored migration
  history and switching from a separate runtime login to `esm_app`.
- Deployment: `scripts/test-deploy` (`make test-deploy`) starts the built images with Podman. It checks that the
  service image declares a health check, becomes ready with an OpenID Connect issuer and with a PASETO key URL,
  and is healthy under `compose.yaml`. It starts each kit in `deploy/` with a stand-in OpenID Connect provider and
  checks that a signed request creates a tenant and stores an encrypted signing secret, and that a person can sign in
  through the web UI and reach the service. It also gives the service the settings in the Entra ID guide, with a token
  shaped like Entra's.
  `scripts/test-docs` checks that the API surface (§9) lists every path of the OpenAPI document, that access control
  (§7.2) names every route that takes no bearer token, that `RECOVERY.md` covers the secret key, and that the README describes
  every `ESM_` setting the source names. It also checks that CI builds the images and checks the minimum supported
  Rust, and that the Makefile passes `--locked` to Cargo.
- **CI.** Also builds the images and runs `make test-deploy` with Podman, and runs `cargo check` with the `rust-version`
  of the crates. The Quadlet units are turned
  into commands by Quadlet's generator and the Helm chart is rendered and run with Podman; neither systemd nor a
  Kubernetes cluster is exercised.
- Not tested: load, failover, production recovery, a real Slack workspace or mail gateway,
  Microsoft Entra ID, the federated single sign-on link.
