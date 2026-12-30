# Extraction candidates

Code that is alike in Enterprise Service Management (ESM) and Project Portfolio Management (PPM), and could move into
**axa** (Rust) or the **Lily design system** (UI). A list only: nothing here has been moved. Line counts and
differences compare the two trees on 2026-12-28, ignoring comment lines. Add to it when something is ported or written
twice.

Paths: `svc` is `*-service-with-rust`, `ui` is `*-ui-with-svelte`.

## Into axa

| Candidate | Where | How alike | What it needs to move |
| --- | --- | --- | --- |
| OpenID Connect access-token verifier (discovery, JWKS with refetch, role map to attributes) | `svc/src/oidc.rs`; PPM `svc/src/auth/oidc.rs` | ESM's is a copy: env prefix, clock and TLS install differ | A settings prefix argument. Fits `axa-paseto-auth` or a sibling crate |
| One guard for PASETO **and** OpenID Connect | ESM `svc/src/auth.rs` (`Gate`, `middleware`) | ESM had to replace `axa::paseto::middleware` to add a second verifier | Let `Guard` take further verifiers, chosen by `iss`. This would delete ESM's middleware |
| Verifier from the environment: inline or published keys, fallback, rotation polling | ESM `Auth::from_env`, `spawn_key_refresh`; PPM `svc/src/auth/verifier.rs` | Same behaviour, written twice | An env prefix and a default audience |
| Read a secret from a variable or a `_FILE` | PPM `svc/src/secret_file.rs`; ESM has no service-side form yet | ESM still needs it | Already generic |
| Tenant transaction with row-level security (`SET LOCAL ROLE`, `set_config`) | ESM `svc/src/db.rs`; PPM `svc/src/db.rs` | Same `begin` idea, different scope settings | Parameterise role and setting names |
| Hash-chained audit log with verification | ESM `svc/src/audit.rs`; PPM `svc/src/compliance/` | Same aim, not compared line by line; PPM adds a keyed MAC | Compare first |
| Signed outbound webhooks | PPM `svc/src/webhooks.rs`; ESM uses `axa::webhooks` | PPM may not need its own | Compare first |

## Into a shared SvelteKit library (backend-for-frontend) — **Extracted to `@axa/sveltekit-bff`**

Extracted on 2026-12-30 into `/Users/jph/git/publicprojects-io/axa-lily-sveltekit-bff` (`@axa/sveltekit-bff`,
with `@axa/sveltekit-bff`, `@axa/sveltekit-bff/kit`, and `@axa/sveltekit-bff/server` entry points) and wired
into ESM locally via a `file:` dependency. Not yet published to npm (so standalone container builds from
`enterprise-service-management-ui-with-svelte/Containerfile` still need the published package once released)
and not yet adopted by PPM.

Not Lily: these are server code, not widgets. A package beside axa (`@axa/sveltekit-bff`) holds them.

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

## Into Lily

| Candidate | Where | Note |
| --- | --- | --- |
| Link buttons lose their text colour | ESM `ui/src/app.css` (`a.button`) | Theme rules use `:where(.button)`, so any app `a { color }` rule wins and contrast fails. A Lily fix removes the workaround |
| App shell: top bar, leftmost hamburger, collapsing nav, theme and text-size pickers | both `ui/src/routes/+layout.svelte` and `app.css` | The same layout rule, built twice |
| Sortable HTML table over Lily DataGrid | both `ui/src/lib/components/DataTable.svelte` | ESM's is a small subset (40 lines against 196) |
| Error notice ("There is a problem") | ESM `ErrorNotice.svelte`; PPM's banners | A GOV.UK-style error summary component |
| Passwordless sign-in form and its messages | both `ui/src/routes/signin` and `verify` | Email field, provider buttons, "check your email", error states |
| Design tokens mapped onto theme tokens, text-size steps | both `app.css` | Could ship as a base stylesheet with the themes |

## Related finding (not an extraction)

The authentication service now requires `X-CSRF-Token` when a session is exchanged for an access token. PPM's
`ui/src/lib/server/auth.ts` sends only the session cookie, so its magic-link sign-in should fail against the current
service. Seen by reading both sides and by ESM failing the same way; PPM itself was not run. One shared library would
have needed the fix once.
