SERVICE := enterprise-service-management-service-with-rust
UI := enterprise-service-management-ui-with-svelte
TEST_DB := postgres://postgres:postgres@127.0.0.1:55471/postgres

DRILL_ENV := AXA_TEST_DB_URL=$(TEST_DB) ESM_DRILL_CLIENT=compose

.PHONY: test test-docs test-service test-ui test-recovery db db-down images test-deploy
test: test-docs test-service test-ui
test-docs:
	scripts/test-docs
db:
	podman compose -f compose.test.yaml up -d --wait
db-down:
	podman compose -f compose.test.yaml down -v
images:
	podman build --format docker -t localhost/esm-service:latest -f $(SERVICE)/Containerfile .
	podman build -t localhost/esm-ui:latest $(UI)
test-deploy: images
	scripts/test-deploy image
	scripts/test-deploy compose
	scripts/test-deploy kits
test-service: db
	cd $(SERVICE) && cargo fmt --all --check && cargo clippy --locked --workspace --all-targets -- -D warnings && $(DRILL_ENV) cargo test --locked --workspace -- --include-ignored
test-recovery: db
	cd $(SERVICE) && $(DRILL_ENV) cargo test --locked --test main -- --ignored --exact recovery_drill
test-ui:
	cd $(UI) && pnpm install --frozen-lockfile && pnpm run lint && pnpm run check && pnpm run test && pnpm run build && pnpm run test:e2e
