import { defineEnvVars } from "@sveltejs/kit/env";

export const variables = defineEnvVars({
  ESM_API_URL: { schema: (input) => input ?? "" },
});
