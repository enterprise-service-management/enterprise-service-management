# Extraction candidates

Code that is alike in Enterprise Service Management (ESM) and Project Portfolio Management (PPM), and could move into
**axa** (Rust), **`axa-sveltekit-bff`** (SvelteKit BFF), or the **Lily design system** (UI). Line counts and
differences originally compared the two trees on 2026-12-28, ignoring comment lines; status updated on 2026-12-30 as
items were extracted and adopted in ESM.

Paths: `svc` is `*-service-with-rust`, `ui` is `*-ui-with-svelte`.

## Into axa — **Core candidates shipped in `axa 0.33.0` and adopted in ESM**

ESM upgraded to `axa 0.33.0` and `axa-test 0.24.0` on 2026-12-30, deleting `svc/src/oidc.rs` (770 lines) and adopting
all five shared runtime primitives below. PPM adoption remains open.

| Candidate | Where | Status in ESM (2026-12-30) | Remaining |
| --- | --- | --- | --- |
| OpenID Connect access-token verifier (discovery, JWKS with refetch, role map to attributes) | `svc/src/oidc.rs` (deleted); PPM `svc/src/auth/oidc.rs` | **Adopted** via `axa::oidc` (`OidcSettings`, `OidcVerifier`), re-exported from `svc/src/lib.rs` | PPM adoption |
| One guard for PASETO **and** OpenID Connect | ESM `svc/src/auth.rs` | **Adopted** via `axa::paseto::Guard::with_verifier` and `verify_claims` | PPM adoption |
| Verifier from the environment: inline or published keys, fallback, rotation polling | ESM `svc/src/auth.rs`, `svc/src/app.rs`; PPM `svc/src/auth/verifier.rs` | **Adopted** via `axa::paseto::key_fetch` (`KeySetSource`, `load_verifier`, `spawn_key_refresh`, gaining `ESM_PASETO_KEYS_FILE`) | PPM adoption |
| Read a secret from a variable or a `_FILE` | ESM `svc/src/secrets.rs`, `svc/src/mail_worker.rs`; PPM `svc/src/secret_file.rs` | **Adopted** via `axa::environment::secret_from_env` | PPM adoption |
| Tenant transaction with row-level security (`SET LOCAL ROLE`, `set_config`) | ESM `svc/src/db.rs`; PPM `svc/src/db.rs` | **Adopted** via `axa::postgres_sqlx::begin_with_role` | PPM adoption |
| Hash-chained audit log with verification | ESM `svc/src/audit.rs`; PPM `svc/src/compliance/` | **Evaluated**: `axa-audit-log` ships in `axa 0.33.0` with its own `axa_audit_log` table schema; ESM retains its existing `audit_log` table for deployed database compatibility | Compare with PPM |
| Signed outbound webhooks | PPM `svc/src/webhooks.rs`; ESM uses `axa::webhooks` | **Already used** by ESM (`axa::webhooks`) | PPM adoption |

## Into a shared SvelteKit library (backend-for-frontend) — **Extracted & published as `axa-sveltekit-bff@0.1.0`**

Extracted on 2026-12-30 into `https://github.com/publicprojects-io/axa-sveltekit-bff`, published to npm
as `axa-sveltekit-bff@0.1.0` (with `axa-sveltekit-bff`, `axa-sveltekit-bff/kit`, and
`axa-sveltekit-bff/server` entry points), and wired into ESM from npm. PPM adoption and Redis
session-store extraction remain open.

Not Lily: these are server code, not widgets. A package beside axa (`axa-sveltekit-bff`) holds them.

| File under `ui/src/lib/server` | Lines differing from PPM |
| --- | --- |
| `oidc.ts` (PKCE, discovery, ID-token checks) | 0 of 439 |
| `oidc-session.ts` (session store, single-flight refresh, idle timeout) | 0 of 441 |
| `patience.ts`, `secret-file.ts`, `../security-headers.ts` | 0 |
| `cookie-policy.ts`, `cookie-config.ts` | environment prefix (`ESM_`, `PPM_`) and one cookie name |
| `auth.ts` (magic link, session to token) | about 60; ESM adds the CSRF header that PPM lacks |
| `session-store.ts` | ESM keeps only the memory store; PPM also has Redis |
| `../../container-server.mjs` | 0 of 23 |

Also the routes `signin/oidc`, `signin/oidc/callback` and `signin/sso` (1 to 12 differing lines, mostly locale paths),
`proxy-guard.ts` (same job, ESM's is a subset), and the unit tests for all of these.

## Into Lily — **Landed in `lily-design-system` `main`; published parts adopted in ESM**

All six candidates landed upstream in `lily-design-system` `main` (commit `a9ca689882`, 2026-12-30). ESM upgraded on
2026-12-30 to the latest published npm releases (`@lilydesignsystem/themes@0.18.1`,
`@lilydesignsystem/svelte-headless@0.27.2`, `@lilydesignsystem/svelte-data-grid@0.13.2`) and adopted every published
piece; items in Lily's `Unreleased` queue await the next npm releases.

| Candidate | Where | Status (2026-12-30) | Remaining |
| --- | --- | --- | --- |
| Link buttons lose their text colour | ESM `ui/src/app.css` (`a.button`, `.skip-link`) | **Adopted**: ESM scopes bare `a` rules with `a:not(.button, .skip-link, [class$="-button"], [class*="-button "])` per Lily's CSS-layers guide and maps `--esm-link` to `--lily-link`; Lily `main` also fixes hero `a.button` contrast | Next `@lilydesignsystem/themes` release (> `0.18.1`) |
| App shell: top bar, leftmost hamburger, collapsing nav, theme and text-size pickers | `ui/src/routes/+layout.svelte` and `app.css` | **Extracted upstream** as `AppShell` top-bar slots in Lily examples; ESM adopted headless `SkipLink` (`#main-content`) while keeping its top-bar-only layout without a sidebar | Optional package promotion & PPM adoption |
| Sortable HTML table over Lily DataGrid | `ui/src/lib/components/DataTable.svelte` | **Extracted upstream** as `SortableTable` in `@lilydesignsystem/svelte-data-grid` (`Unreleased` on `main`); ESM upgraded to `0.13.2` | Adopt `SortableTable` once `@lilydesignsystem/svelte-data-grid` > `0.13.2` publishes |
| Error notice ("There is a problem") | ESM `ErrorNotice.svelte`; PPM's banners | **Extracted upstream** (`recipes/error-summary/error-notice.html` and `ErrorNotice.svelte` composition); ESM aligned `ErrorNotice.svelte` with Lily's `ErrorSummary` / `.error-notice` styling and `focus()` export | Optional package promotion & PPM adoption |
| Passwordless sign-in form and its messages | `ui/src/routes/signin` and `verify` | **Extracted upstream** as `PasswordlessSignIn` composition in Lily examples | Optional package promotion & ESM/PPM adoption |
| Design tokens mapped onto theme tokens, text-size steps | `ui/src/app.css` | **Adopted**: ESM removed its 6 duplicate `:root[data-text-size="..."]` rules (all 10 steps + `data-motion="reduce"` ship in every `@lilydesignsystem/themes@0.18.1` sheet) and mapped `--esm-link`, `--esm-danger`, and `--esm-border-strong` onto `--lily-link`, `--lily-error-text`, and `--lily-border-strong` | Optionally import standalone `@lilydesignsystem/themes/preferences.css` once > `0.18.1` publishes |

## Related finding (not an extraction)

The authentication service now requires `X-CSRF-Token` when a session is exchanged for an access token. PPM's
`ui/src/lib/server/auth.ts` sends only the session cookie, so its magic-link sign-in should fail against the current
service. Seen by reading both sides and by ESM failing the same way; PPM itself was not run. Adopting
`axa-sveltekit-bff@0.1.0` in PPM fixes this in one place.
