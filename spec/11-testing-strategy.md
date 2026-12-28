## 11. Testing strategy

- Domain rules: unit tests, no database.
- Service: end-to-end tests through the real router with real signed tokens, each on its own database
  (`axa-test`), `#[ignore]`d without `AXA_TEST_DB_URL`; run with `compose.test.yaml`.
- UI: vitest for pure logic; Playwright with axe against a stubbed backend.
- Not tested: load, failover, restore, a real Slack workspace, a real identity provider or mail gateway.
