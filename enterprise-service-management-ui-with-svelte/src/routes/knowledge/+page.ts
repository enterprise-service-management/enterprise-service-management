import type { PageLoad } from "./$types";
import { read, readPage } from "#lib/api/load.js";
import type { Article, Department, TenantLanguages } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch, url, parent }) => {
  const { me } = await parent();
  const isStaff = Boolean(me?.admin || (me?.departments.length ?? 0) > 0);
  const stale = isStaff && url.searchParams.get("stale") === "true";
  const path = stale
    ? "/knowledge?all=true&stale=true"
    : isStaff
      ? "/knowledge?all=true"
      : "/knowledge";
  const [articles, departments, languages] = await Promise.all([
    readPage<Article>(fetch, path, url),
    read<Department[]>(fetch, "/departments"),
    read<TenantLanguages>(fetch, "/languages"),
  ]);
  return {
    title: "Knowledge",
    articles,
    departments,
    languages,
    stale,
    isStaff,
  };
};
