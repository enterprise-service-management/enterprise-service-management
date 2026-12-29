## 11. Testing strategy

- Domain rules: unit tests, no database.
- Service: end-to-end tests through the real router with real signed tokens, each on its own database
  (`axa-test`), `#[ignore]`d without `AXA_TEST_DB_URL`; run with `compose.test.yaml`.
- OpenAPI tests compare documented operations with the actual route table in both directions,
  check local references, parameters, authentication and response definitions, and exercise
  delivery of the checked-in JSON through the guarded service. A PostgreSQL test runs the
  documented examples from department setup through request approval.
- Traffic tests use two routers sharing PostgreSQL, simultaneous request retries, expired key
  reuse during cleanup, changed permissions and case erasure. Chromium simulates a lost response.
- Email tests submit MIME through the router and simulate gateway delivery, lease expiry and acknowledgement.
- UI: vitest for pure logic and the sign-on code; Playwright with axe against stand-ins for the service, the
  authentication service and an OpenID Connect provider.
- By hand, 2026-12-28: magic link against the real authentication service, and direct sign-in against Keycloak
  26.8. Not automated.
- Not tested: load, failover, restore, a real Slack workspace or mail gateway, Microsoft Entra ID, the federated
  single sign-on link.
