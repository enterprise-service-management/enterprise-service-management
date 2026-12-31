import { describe, expect, it } from "vitest";
import { scheduleState } from "../../src/lib/schedules.js";

describe("scheduleState", () => {
  const ran = "2027-01-01T09:00:00Z";

  it("tells a finished one-off from a schedule the service switched off", () => {
    const state = (
      active: boolean,
      interval_days: number | null,
      last_run_at: string | null,
    ) => scheduleState({ active, interval_days, last_run_at });

    expect(state(true, 30, null)).toBe("Active");
    expect(state(true, null, null)).toBe("Active");
    expect(state(false, null, ran)).toBe("Done");
    expect(state(false, null, null)).toBe("Switched off");
    expect(state(false, 30, null)).toBe("Switched off");
    expect(state(false, 30, ran)).toBe("Switched off");
  });
});
