import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type {
  DefaultSlaPolicy,
  Department,
  OlaPolicy,
  SlaPolicy,
} from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => {
  const [policies, defaults, olas, departments] = await Promise.all([
    read<SlaPolicy[]>(fetch, "/sla-policies"),
    read<DefaultSlaPolicy[]>(fetch, "/sla-policies/defaults"),
    read<OlaPolicy[]>(fetch, "/ola-policies"),
    read<Department[]>(fetch, "/departments"),
  ]);
  return {
    title: "Service level (SLA) policies",
    policies,
    defaults,
    olas,
    departments,
  };
};
