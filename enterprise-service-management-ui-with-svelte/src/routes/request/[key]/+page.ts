import { error } from "@sveltejs/kit";
import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { CatalogueItem } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch, params, url }) => {
  const items = await read<CatalogueItem[]>(fetch, "/catalogue");
  const item = items.find((i) => i.key === params.key);
  if (!item) error(404, "No such catalogue item.");
  return {
    title: item.name,
    item,
    prefill: {
      subject: (url.searchParams.get("subject") ?? "").slice(0, 200),
      description: (url.searchParams.get("description") ?? "").slice(0, 2000),
    },
  };
};
