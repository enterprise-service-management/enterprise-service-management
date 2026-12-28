import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { Asset } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => ({
  title: "Assets",
  assets: await read<Asset[]>(fetch, "/assets"),
});
