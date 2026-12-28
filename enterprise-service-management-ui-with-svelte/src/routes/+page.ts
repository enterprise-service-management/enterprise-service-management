import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { CatalogueItem } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => ({
  title: "Service portal",
  items: await read<CatalogueItem[]>(fetch, "/catalogue"),
});
