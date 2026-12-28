import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { CatalogueItem, Department, Workflow } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => {
  const [items, departments, workflows] = await Promise.all([
    read<CatalogueItem[]>(fetch, "/catalogue?all=true"),
    read<Department[]>(fetch, "/departments"),
    read<Workflow[]>(fetch, "/workflows"),
  ]);
  return { title: "Catalogue items", items, departments, workflows };
};
