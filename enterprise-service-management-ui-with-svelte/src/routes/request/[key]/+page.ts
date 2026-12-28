import { error } from "@sveltejs/kit";
import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { CatalogueItem } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch, params }) => {
  const items = await read<CatalogueItem[]>(fetch, "/catalogue");
  const item = items.find((i) => i.key === params.key);
  if (!item) error(404, "No such catalogue item.");
  return { title: item.name, item };
};
