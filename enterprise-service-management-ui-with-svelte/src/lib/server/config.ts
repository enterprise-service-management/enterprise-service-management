import * as env from "$app/env/private";

/** Base URL of the Rust service, without a trailing slash. */
export const apiUrl = (): string =>
  (env.ESM_API_URL || "http://localhost:1241").replace(/\/+$/, "");
