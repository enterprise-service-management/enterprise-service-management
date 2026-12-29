import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { AnalyticsTrends, ProcessEdge, Summary } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch, url }) => {
  const days = url.searchParams.get("days") ?? "30";
  const safeDays = ["30", "90", "365"].includes(days) ? days : "30";
  const [summary, process, trends] = await Promise.all([
    read<Summary>(fetch, "/analytics/summary"),
    read<ProcessEdge[]>(fetch, "/analytics/process"),
    read<AnalyticsTrends>(fetch, `/analytics/trends?days=${safeDays}`),
  ]);
  return { title: "Insight", summary, process, trends, days: safeDays };
};
