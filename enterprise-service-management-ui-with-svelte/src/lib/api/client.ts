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

export async function api<T>(
  path: string,
  options: { method?: string; body?: unknown; fetch?: Fetch } = {},
): Promise<T> {
  const { method = "GET", body } = options;
  const response = await (options.fetch ?? fetch)(`/api/proxy/api${path}`, {
    method,
    headers: body === undefined ? {} : { "content-type": "application/json" },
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
