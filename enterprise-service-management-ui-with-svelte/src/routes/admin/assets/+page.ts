import type { PageLoad } from "./$types";
import { readPage } from "#lib/api/load.js";
import type { Asset } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch, url }) => ({
  title: "Assets",
  assets: await readPage<Asset>(fetch, "/assets?all=true", url),
});
