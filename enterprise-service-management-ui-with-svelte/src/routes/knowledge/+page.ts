import type { PageLoad } from "./$types";
import { read, readPage } from "#lib/api/load.js";
import type { Article, Department } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch, url, parent }) => {
  const { me } = await parent();
  const path =
    me?.admin || (me?.departments.length ?? 0) > 0
      ? "/knowledge?all=true"
      : "/knowledge";
  const [articles, departments] = await Promise.all([
    readPage<Article>(fetch, path, url),
    read<Department[]>(fetch, "/departments"),
  ]);
  return { title: "Knowledge", articles, departments };
};
