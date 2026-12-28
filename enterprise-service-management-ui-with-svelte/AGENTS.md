# AGENTS.md: ESM web UI

Read [spec/index.md](spec/index.md) first; a behaviour change edits the spec, the code and a test together.

- SvelteKit 3, Svelte 5 runes only, TypeScript strict (`noUncheckedIndexedAccess`), pnpm, adapter-node, SPA
  (`ssr = false`).
- BFF: the browser never holds a token. All API calls go through `/api/proxy` (`src/lib/api/client.ts`). Do not
  loosen `src/lib/server/proxy-guard.ts`.
- Strict CSP (`vite.config.ts`): no `style="…"` attributes; use classes or `style:` directives.
- Top navigation bar with the hamburger leftmost; no sidebar.
- Logic lives in pure modules (`src/lib/rules.ts`, `form-view.ts`, `case-view.ts`, `builder.ts`) with unit tests.
  `rules.ts` must match the service's `domain/src/rules.rs`, and `case-view.ts` its `Status::may_become`.
- Request and response shapes are in `src/lib/api/types.ts`; change them with the service's `src/routes/*.rs`.
- One `button.primary` per screen. Lily components where they fit (`DataTable` wraps Lily's DataGrid).
- English only (`en-001`).

Gates: `pnpm run lint`, `pnpm run check`, `pnpm test`, `pnpm run build`, `pnpm run test:e2e` (set `PW_PORT` if
4193 is taken).
