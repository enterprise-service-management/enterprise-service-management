import type { PageLoad } from "./$types";
import { read, readPage } from "#lib/api/load.js";
import type { Article, Department } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch, url, parent }) => {
  const { me } = await parent();
  const isStaff = Boolean(me?.admin || (me?.departments.length ?? 0) > 0);
  const stale = isStaff && url.searchParams.get("stale") === "true";
  const path = stale
    ? "/knowledge?all=true&stale=true"
    : isStaff
      ? "/knowledge?all=true"
      : "/knowledge";
  const [articles, departments] = await Promise.all([
    readPage<Article>(fetch, path, url),
    read<Department[]>(fetch, "/departments"),
  ]);
  return { title: "Knowledge", articles, departments, stale, isStaff };
};
