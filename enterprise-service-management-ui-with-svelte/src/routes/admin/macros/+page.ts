import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { AgentMacro, Department } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => {
  const [macros, departments] = await Promise.all([
    read<AgentMacro[]>(fetch, "/macros"),
    read<Department[]>(fetch, "/departments"),
  ]);
  return { title: "Macros", macros, departments };
};
