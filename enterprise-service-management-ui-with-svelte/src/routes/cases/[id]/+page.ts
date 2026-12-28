import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { Asset, CaseDetail, CaseHeading } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch, params }) => {
  const found = await read<CaseDetail>(
    fetch,
    `/cases/${encodeURIComponent(params.id)}`,
  );
  // Only the owning department links cases and attaches assets.
  const [others, assets] = found.can_work
    ? await Promise.all([
        read<CaseHeading[]>(fetch, "/cases"),
        read<Asset[]>(fetch, "/assets"),
      ])
    : [[], []];
  return { title: `Case ${found.number}`, found, others, assets };
};
