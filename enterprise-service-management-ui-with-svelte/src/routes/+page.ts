import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { CatalogueItem, StatusNotice } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => {
  const [items, notices] = await Promise.all([
    read<CatalogueItem[]>(fetch, "/catalogue"),
    read<{ items: StatusNotice[] }>(fetch, "/status-notices"),
  ]);
  return {
    title: "Service portal",
    items,
    notices: notices.items,
  };
};
