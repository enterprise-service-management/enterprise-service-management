// Browser calls go to the same-origin proxy, which adds the token.

export class ApiError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

type Fetch = typeof fetch;

/** One pending submission per action on the current page. Keep the key across
 * transport and refresh failures, and discard it when the caller finishes. */
export function submissionKeys() {
  const pending = new Map<string, { body: string; key: string }>();
  return {
    forBody(action: string, value: unknown): string {
      const body = JSON.stringify(value);
      const last = pending.get(action);
      if (last && last.body === body) return last.key;
      const key = Array.from(
        crypto.getRandomValues(new Uint8Array(16)),
        (byte) => byte.toString(16).padStart(2, "0"),
      ).join("");
      pending.set(action, { body, key });
      return key;
    },
    finish(action: string) {
      pending.delete(action);
    },
  };
}

export async function api<T>(
  path: string,
  options: {
    method?: string;
    body?: unknown;
    fetch?: Fetch;
    idempotencyKey?: string;
  } = {},
): Promise<T> {
  const { method = "GET", body } = options;
  const response = await (options.fetch ?? fetch)(`/api/proxy/api${path}`, {
    method,
    headers: {
      ...(body === undefined ? {} : { "content-type": "application/json" }),
      ...(options.idempotencyKey
        ? { "idempotency-key": options.idempotencyKey }
        : {}),
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await response.text();
  let parsed: unknown = null;
  try {
    parsed = text ? JSON.parse(text) : null;
  } catch {
    // Not JSON: the status says enough.
  }
  if (!response.ok) {
    const problem = parsed as {
      detail?: string;
      description?: string;
      title?: string;
    } | null;
    throw new ApiError(
      response.status,
      problem?.detail ??
        problem?.description ??
        problem?.title ??
        `Request failed (${response.status}).`,
    );
  }
  return parsed as T;
}

export const messageOf = (error: unknown): string =>
  error instanceof Error ? error.message : "Something went wrong.";
