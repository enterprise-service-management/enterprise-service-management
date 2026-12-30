import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { Department, Runbook } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => {
  const [runbooksRes, departments] = await Promise.all([
    read<{ items: Runbook[] }>(fetch, "/runbooks"),
    read<Department[]>(fetch, "/departments"),
  ]);
  return {
    title: "Operational runbooks",
    runbooks: runbooksRes.items ?? [],
    departments,
  };
};
