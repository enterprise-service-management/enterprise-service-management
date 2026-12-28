import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { AuditEntry } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => ({
  title: "Audit log",
  entries: await read<AuditEntry[]>(fetch, "/audit"),
});
