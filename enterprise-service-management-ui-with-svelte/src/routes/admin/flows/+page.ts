import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { CatalogueItem, Department, GuidedFlow } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => {
  const [flowsRes, departments, catalogue] = await Promise.all([
    read<{ items: GuidedFlow[] }>(fetch, "/flows?all=true"),
    read<Department[]>(fetch, "/departments"),
    read<CatalogueItem[]>(fetch, "/catalogue"),
  ]);
  return {
    title: "Guided flows",
    flows: flowsRes.items ?? [],
    departments,
    catalogue,
  };
};
