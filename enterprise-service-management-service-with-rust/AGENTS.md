# AGENTS.md — Service

Read [`../spec/index.md`](../spec/index.md) first.

| Question | Answer |
| --- | --- |
| Run | `cargo run -- start` (needs `DB_URL` and `ESM_PASETO_KEYS` or `_URL`; port 1241) |
| Migrate | `cargo run -- db migrate` |
| Lint | `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings` |
| Test | `AXA_TEST_DB_URL=… cargo test --workspace -- --include-ignored` |
| Pure rules | `domain/src/` |
| Routes | `src/routes/` |
