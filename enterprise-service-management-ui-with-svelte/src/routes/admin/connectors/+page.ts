import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { Department, ExternalConnector } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => {
  const [res, departments] = await Promise.all([
    read<{ items: ExternalConnector[] }>(fetch, "/connectors"),
    read<Department[]>(fetch, "/departments"),
  ]);
  return {
    title: "External connectors",
    connectors: res.items ?? [],
    departments,
  };
};
