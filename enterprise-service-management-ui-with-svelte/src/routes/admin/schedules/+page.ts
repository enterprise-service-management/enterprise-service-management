import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { CatalogueItem, ScheduledRequest } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => {
  const [schedules, catalogue] = await Promise.all([
    read<ScheduledRequest[]>(fetch, "/schedules"),
    read<CatalogueItem[]>(fetch, "/catalogue"),
  ]);
  return { title: "Schedules", schedules, catalogue };
};
