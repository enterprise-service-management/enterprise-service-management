import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { StatusNotice } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => {
  const res = await read<{ items: StatusNotice[] }>(
    fetch,
    "/status-notices?all=true",
  );
  return {
    title: "Service status advisories",
    notices: res.items ?? [],
  };
};
