import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { Webhook } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => ({
  title: "Webhooks",
  webhooks: await read<Webhook[]>(fetch, "/webhooks"),
});
