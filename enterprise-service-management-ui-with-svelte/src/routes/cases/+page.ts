import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { CaseHeading } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch, url }) => {
  const filter = {
    status: url.searchParams.get("status") ?? "",
    queue: url.searchParams.get("queue") ?? "",
    mine: url.searchParams.get("mine") === "true",
  };
  const query = new URLSearchParams();
  if (filter.status) query.set("status", filter.status);
  if (filter.queue) query.set("queue", filter.queue);
  if (filter.mine) query.set("mine", "true");
  return {
    title: "Cases",
    filter,
    cases: await read<CaseHeading[]>(
      fetch,
      `/cases${query.size ? `?${query}` : ""}`,
    ),
  };
};
