import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { Department, StarterPackSummary } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => {
  const [departments, packs] = await Promise.all([
    read<Department[]>(fetch, "/departments"),
    read<StarterPackSummary[]>(fetch, "/starter-packs"),
  ]);
  return {
    title: "Departments",
    departments,
    packs,
  };
};
