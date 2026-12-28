// What the BFF proxy accepts from the browser.
//
// - Only `/api/...` is forwarded, and not `/api/channels` (machine intake).
//   SCIM lives under `/scim`, so it is outside `/api`.
// - The browser's `Authorization` and cookies are never forwarded.
// - A state-changing request from another site is refused.

const DROPPED_REQUEST_HEADERS = [
  "authorization",
  "cookie",
  "host",
  "connection",
  "content-length",
  "transfer-encoding",
  "x-forwarded-for",
  "x-forwarded-host",
  "x-forwarded-proto",
  "forwarded",
  "x-real-ip",
  "origin",
  "referer",
  "sec-fetch-site",
  "sec-fetch-mode",
  "sec-fetch-dest",
  "sec-fetch-user",
];

export function forwardedRequestHeaders(browser: Headers): Headers {
  const out = new Headers(browser);
  for (const name of DROPPED_REQUEST_HEADERS) out.delete(name);
  return out;
}

// eslint-disable-next-line no-control-regex
const UNSAFE = /[\\\x00-\x1f\x7f]/;

export function allowedProxyPath(path: string): boolean {
  if (!path.startsWith("api/") || UNSAFE.test(path)) return false;
  const segments = path.split("/");
  if (segments.some((s) => s === "" || s === "." || s === "..")) return false;
  return segments[1]?.toLowerCase() !== "channels";
}

/** The upstream URL, each segment encoded again so it cannot change meaning. */
export function upstreamUrl(
  base: string,
  path: string,
  search: string,
): string {
  return `${base}/${path.split("/").map(encodeURIComponent).join("/")}${search}`;
}

/** Why a request must be refused as cross-site, or `null` when it may pass. */
export function crossSiteRefusal(
  method: string,
  headers: Headers,
  appOrigin: string,
): string | null {
  if (["GET", "HEAD", "OPTIONS"].includes(method.toUpperCase())) return null;
  const origin = headers.get("origin");
  if (origin !== null) {
    return origin === appOrigin
      ? null
      : "cross-site request refused: Origin does not match";
  }
  const site = headers.get("sec-fetch-site");
  if (site !== null && site !== "same-origin" && site !== "none") {
    return "cross-site request refused: Sec-Fetch-Site is " + site;
  }
  return null;
}

/** Reads a body, giving `null` as soon as it exceeds `maxBytes`. */
export async function readBoundedBody(
  request: Request,
  maxBytes: number,
): Promise<Uint8Array<ArrayBuffer> | null> {
  if (Number(request.headers.get("content-length") ?? "0") > maxBytes)
    return null;
  const chunks: Uint8Array[] = [];
  let total = 0;
  const reader = request.body?.getReader();
  while (reader) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > maxBytes) {
      await reader.cancel();
      return null;
    }
    chunks.push(value);
  }
  const out = new Uint8Array(new ArrayBuffer(total));
  let offset = 0;
  for (const chunk of chunks) {
    out.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return out;
}
