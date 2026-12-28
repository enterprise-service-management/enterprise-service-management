import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { Article, Department } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => {
  const [articles, departments] = await Promise.all([
    read<Article[]>(fetch, "/knowledge"),
    read<Department[]>(fetch, "/departments"),
  ]);
  return { title: "Knowledge", articles, departments };
};
