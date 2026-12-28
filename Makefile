SERVICE := enterprise-service-management-service-with-rust
UI := enterprise-service-management-ui-with-svelte
TEST_DB := postgres://postgres:postgres@127.0.0.1:55471/postgres

.PHONY: test test-service test-ui db db-down
test: test-service test-ui
db:
	podman compose -f compose.test.yaml up -d --wait
db-down:
	podman compose -f compose.test.yaml down -v
test-service: db
	cd $(SERVICE) && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && AXA_TEST_DB_URL=$(TEST_DB) cargo test --workspace -- --include-ignored
test-ui:
	cd $(UI) && pnpm install --frozen-lockfile && pnpm run lint && pnpm run check && pnpm run test && pnpm run build && pnpm run test:e2e
