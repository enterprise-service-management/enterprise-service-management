import type { PageLoad } from "./$types";
import { readPage } from "#lib/api/load.js";
import type { Task } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch, url }) => ({
  title: "Tasks",
  tasks: await readPage<Task>(fetch, "/tasks", url),
});
