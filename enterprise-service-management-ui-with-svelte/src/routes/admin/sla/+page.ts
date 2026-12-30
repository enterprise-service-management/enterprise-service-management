import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { Department, OlaPolicy, SlaPolicy } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => {
  const [policies, olas, departments] = await Promise.all([
    read<SlaPolicy[]>(fetch, "/sla-policies"),
    read<OlaPolicy[]>(fetch, "/ola-policies"),
    read<Department[]>(fetch, "/departments"),
  ]);
  return { title: "Service level (SLA) policies", policies, olas, departments };
};
