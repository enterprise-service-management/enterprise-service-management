import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { Task } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => ({
  title: "Tasks",
  tasks: await read<Task[]>(fetch, "/tasks"),
});
