// For `load` functions: an expired session goes to sign-in, and other
// refusals become the error page with the service's own words.

import { error, redirect } from "@sveltejs/kit";
import { api, ApiError } from "./client.js";

export async function read<T>(fetchFn: typeof fetch, path: string): Promise<T> {
  try {
    return await api<T>(path, { fetch: fetchFn });
  } catch (e) {
    if (e instanceof ApiError) {
      if (e.status === 401) redirect(303, "/signin");
      error(e.status, e.message);
    }
    throw e;
  }
}
