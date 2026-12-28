# AGENTS.md — Enterprise Service Management

Entry point for AI coding agents at the repository root.

| Project | Directory | Guide |
| --- | --- | --- |
| Service (Axum and axa REST API, PostgreSQL) | `enterprise-service-management-service-with-rust` | [AGENTS.md](enterprise-service-management-service-with-rust/AGENTS.md) |
| Web UI (SvelteKit, Svelte 5, Lily) | `enterprise-service-management-ui-with-svelte` | [AGENTS.md](enterprise-service-management-ui-with-svelte/AGENTS.md) |

## How work is done here

1. **Spec first.** [`spec/`](spec/index.md) is the source of truth. One behavioural change is one commit with a spec,
   code and test edit.
2. **One item, one commit.** Stage named files, never `git add -A`. Treat the repository as public: no secrets or
   personal details in files or messages.
3. **Say plainly what is not built or not tested.** Every `CHANGELOG.md` entry states it. Do not weaken a guard to get green.
4. **Gates** before a commit:

```bash
make test            # service (with the test database) and UI
```

## Easy to get wrong

- Every tenant statement runs on a `db::begin` transaction. A statement on `ctx.db` skips row-level security;
  only the `tenants` table and tenant listing may do that.
- A new tenant table needs a `tenant` column, a place in the migration's row-security list and grants.
- A new way to reach a case goes through `load` in `routes/cases.rs`; an unseen case is `404`.
- Every change writes `audit::record` in the same transaction. Audit detail holds ids and states, never case content.
- Use Podman, not Docker.
