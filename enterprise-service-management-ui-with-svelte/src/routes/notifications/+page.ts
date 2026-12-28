import type { PageLoad } from "./$types";
import { readPage } from "#lib/api/load.js";
import type { InboxEntry } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch, url }) => ({
  title: "Notifications",
  inbox: await readPage<InboxEntry>(fetch, "/notifications", url),
});
