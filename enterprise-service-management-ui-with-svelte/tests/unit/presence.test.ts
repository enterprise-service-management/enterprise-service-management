import { describe, expect, it } from "vitest";
import { PRESENCE_IDLE_MS, presenceDue } from "../../src/lib/presence";

describe("presence polling", () => {
  it("goes on only while the tab is shown and the person is using it", () => {
    expect(presenceDue(1_000, 0, false)).toBe(true);
    expect(presenceDue(PRESENCE_IDLE_MS - 1, 0, false)).toBe(true);
    expect(presenceDue(PRESENCE_IDLE_MS, 0, false)).toBe(false);
    expect(presenceDue(1_000, 0, true)).toBe(false);
  });

  it("waits for only a few minutes, so that idle sign-out still happens", () => {
    expect(PRESENCE_IDLE_MS).toBeLessThanOrEqual(5 * 60_000);
  });
});
