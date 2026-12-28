import { error } from "@sveltejs/kit";
import type { LayoutLoad } from "./$types";

export const load: LayoutLoad = async ({ parent }) => {
  const { me } = await parent();
  // The service enforces this; here it only saves showing forms that would fail.
  if (!me?.admin) error(403, "Administrators only.");
};
