export const PAGE_SIZE = 50;

export function pageNumber(value: string | null): number {
  const page = Number(value);
  return Number.isSafeInteger(page) && page >= 1 && page <= 100_000 ? page : 1;
}

export function pagePath(path: string, page: number): string {
  const query = new URLSearchParams({ limit: String(PAGE_SIZE + 1) });
  if (page > 1) query.set("offset", String((page - 1) * PAGE_SIZE));
  const sep = path.includes("?") ? "&" : "?";
  return `${path}${sep}${query}`;
}
