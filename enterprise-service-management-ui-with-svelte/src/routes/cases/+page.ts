import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { CaseHeading } from "#lib/api/types.js";
import { listPath } from "#lib/case-view.js";
import { pageNumber, PAGE_SIZE } from "#lib/paging.js";

export const load: PageLoad = async ({ fetch, url }) => {
  const filter = {
    status: url.searchParams.get("status") ?? "",
    queue: url.searchParams.get("queue") ?? "",
    kind: url.searchParams.get("kind") ?? "",
    mine: url.searchParams.get("mine") === "true",
    assigned: url.searchParams.get("assigned") === "true",
  };
  const page = pageNumber(url.searchParams.get("page"));
  const rows = await read<CaseHeading[]>(fetch, listPath(filter, page));
  return {
    title: "Cases",
    filter,
    page,
    more: rows.length > PAGE_SIZE,
    cases: rows.slice(0, PAGE_SIZE),
  };
};
