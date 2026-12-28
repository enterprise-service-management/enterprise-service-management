import type { PageLoad } from "./$types";
import { read, readPage } from "#lib/api/load.js";
import type { Article, Department } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch, url }) => {
  const [articles, departments] = await Promise.all([
    readPage<Article>(fetch, "/knowledge", url),
    read<Department[]>(fetch, "/departments"),
  ]);
  return { title: "Knowledge", articles, departments };
};
