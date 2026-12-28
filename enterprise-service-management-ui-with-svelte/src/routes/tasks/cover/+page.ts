import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { ApprovalCover } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => ({
  title: "Approval cover",
  covers: await read<ApprovalCover[]>(fetch, "/approval-cover"),
});
