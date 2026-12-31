import type { ScheduledRequest } from "./api/types.js";

/**
 * A one-off that has run is done. Any other inactive schedule was switched off
 * by the service, which could not open its case.
 */
export function scheduleState(
  item: Pick<ScheduledRequest, "active" | "interval_days" | "last_run_at">,
): "Active" | "Done" | "Switched off" {
  if (item.active) return "Active";
  return item.interval_days === null && item.last_run_at !== null
    ? "Done"
    : "Switched off";
}
