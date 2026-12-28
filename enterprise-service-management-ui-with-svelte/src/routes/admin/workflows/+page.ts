import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { Department, Workflow } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => {
  const [workflows, departments] = await Promise.all([
    read<Workflow[]>(fetch, "/workflows"),
    read<Department[]>(fetch, "/departments"),
  ]);
  return { title: "Workflow builder", workflows, departments };
};
