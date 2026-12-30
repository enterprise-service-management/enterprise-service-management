import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type {
  AgentMacro,
  Asset,
  CaseDetail,
  CaseHeading,
  CatalogueItem,
  DirectoryUser,
  Runbook,
} from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch, params }) => {
  const found = await read<CaseDetail>(
    fetch,
    `/cases/${encodeURIComponent(params.id)}`,
  );
  // Only the owning department links cases, attaches assets, assigns people, spawns sub-cases, applies runbooks and uses macros.
  const [others, assets, users, macros, catalogue, runbooksRes] = found.can_work
    ? await Promise.all([
        read<CaseHeading[]>(fetch, "/cases"),
        read<Asset[]>(fetch, "/assets"),
        read<DirectoryUser[]>(fetch, "/users"),
        read<AgentMacro[]>(fetch, "/macros"),
        read<CatalogueItem[]>(fetch, "/catalogue"),
        read<{ items: Runbook[] }>(fetch, "/runbooks"),
      ])
    : [[], [], [], [], [], { items: [] }];
  return {
    title: `Case ${found.number}`,
    found,
    others,
    assets,
    users,
    macros,
    catalogue,
    runbooks: runbooksRes.items ?? [],
  };
};
