import type { PageLoad } from "./$types";
import { readPage } from "#lib/api/load.js";
import type { Asset } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch, url }) => {
  const kind = url.searchParams.get("kind")?.trim() ?? "";
  const site = url.searchParams.get("site")?.trim() ?? "";
  const maintenance = url.searchParams.get("maintenance")?.trim() ?? "";
  const params = new URLSearchParams({ all: "true" });
  if (kind) params.set("kind", kind);
  if (site) params.set("site", site);
  if (maintenance === "true" || maintenance === "false") {
    params.set("maintenance", maintenance);
  }
  return {
    title: "Assets",
    filters: { kind, site, maintenance },
    assets: await readPage<Asset>(fetch, `/assets?${params.toString()}`, url),
  };
};
