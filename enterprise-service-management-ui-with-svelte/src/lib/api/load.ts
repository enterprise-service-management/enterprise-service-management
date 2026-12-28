// For `load` functions: an expired session goes to sign-in, and other
// refusals become the error page with the service's own words.

import { error, redirect } from "@sveltejs/kit";
import { PAGE_SIZE, pageNumber, pagePath } from "../paging.js";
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

/** Ask for one extra row so exact multiples do not offer an empty next page. */
export async function readPage<T>(
  fetchFn: typeof fetch,
  path: string,
  url: URL,
) {
  const page = pageNumber(url.searchParams.get("page"));
  const rows = await read<T[]>(fetchFn, pagePath(path, page));
  return {
    page,
    more: rows.length > PAGE_SIZE,
    rows: rows.slice(0, PAGE_SIZE),
  };
}
