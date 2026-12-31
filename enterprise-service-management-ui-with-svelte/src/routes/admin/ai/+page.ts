import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { AiPolicy } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => {
  const [policy, semantic] = await Promise.all([
    read<AiPolicy>(fetch, "/ai/policy"),
    read<{ enabled: boolean }>(fetch, "/settings/semantic"),
  ]);
  return {
    title: "AI & similar-wording settings",
    policy,
    semanticEnabled: Boolean(semantic.enabled),
  };
};
