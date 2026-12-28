import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { CaseDetail } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch, params }) => {
  const found = await read<CaseDetail>(
    fetch,
    `/cases/${encodeURIComponent(params.id)}`,
  );
  return { title: `Case ${found.number}`, found };
};
