import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { ChangeCalendar } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => {
  const calendar = await read<ChangeCalendar>(fetch, "/changes/calendar");
  return {
    title: "Change calendar",
    calendar,
  };
};
