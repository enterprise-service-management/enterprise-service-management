import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type {
  Asset,
  CaseDetail,
  CaseHeading,
  DirectoryUser,
} from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch, params }) => {
  const found = await read<CaseDetail>(
    fetch,
    `/cases/${encodeURIComponent(params.id)}`,
  );
  // Only the owning department links cases, attaches assets and assigns people.
  const [others, assets, users] = found.can_work
    ? await Promise.all([
        read<CaseHeading[]>(fetch, "/cases"),
        read<Asset[]>(fetch, "/assets"),
        read<DirectoryUser[]>(fetch, "/users"),
      ])
    : [[], [], []];
  return { title: `Case ${found.number}`, found, others, assets, users };
};
