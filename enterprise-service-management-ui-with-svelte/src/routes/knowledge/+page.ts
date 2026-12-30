import type { PageLoad } from "./$types";
import { read, readPage } from "#lib/api/load.js";
import type {
  Article,
  Department,
  GuidedFlow,
  TenantLanguages,
} from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch, url, parent }) => {
  const { me } = await parent();
  const isStaff = Boolean(me?.admin || (me?.departments.length ?? 0) > 0);
  const stale = isStaff && url.searchParams.get("stale") === "true";
  const path = stale
    ? "/knowledge?all=true&stale=true"
    : isStaff
      ? "/knowledge?all=true"
      : "/knowledge";
  const [articles, departments, languages, flowsRes] = await Promise.all([
    readPage<Article>(fetch, path, url),
    read<Department[]>(fetch, "/departments"),
    read<TenantLanguages>(fetch, "/languages"),
    read<{ items: GuidedFlow[] }>(fetch, "/flows"),
  ]);
  return {
    title: "Knowledge",
    articles,
    departments,
    languages,
    flows: flowsRes.items ?? [],
    stale,
    isStaff,
  };
};
