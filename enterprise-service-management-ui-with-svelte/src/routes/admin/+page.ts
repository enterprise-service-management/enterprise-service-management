import type { PageLoad } from "./$types";
import { read } from "#lib/api/load.js";
import type { Department } from "#lib/api/types.js";

export const load: PageLoad = async ({ fetch }) => ({
  title: "Departments",
  departments: await read<Department[]>(fetch, "/departments"),
});
