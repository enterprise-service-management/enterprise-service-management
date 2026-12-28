import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { ProcessEdge, Summary } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => {
  const [summary, process] = await Promise.all([
    read<Summary>(fetch, "/analytics/summary"),
    read<ProcessEdge[]>(fetch, "/analytics/process"),
  ]);
  return { title: "Insight", summary, process };
};
