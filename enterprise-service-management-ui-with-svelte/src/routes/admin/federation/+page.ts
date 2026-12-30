import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { CatalogueItem, FederationPeer } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => {
  const [peersRes, catalogue] = await Promise.all([
    read<{ items: FederationPeer[] }>(fetch, "/federation/peers"),
    read<CatalogueItem[]>(fetch, "/catalogue"),
  ]);
  return {
    title: "Federation peers",
    peers: peersRes.items ?? [],
    catalogue,
  };
};
