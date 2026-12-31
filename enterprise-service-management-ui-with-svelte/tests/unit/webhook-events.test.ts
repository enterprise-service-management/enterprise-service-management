import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { WEBHOOK_EVENTS } from "../../src/lib/webhook-events";

const admin = readFileSync(
  new URL(
    "../../../enterprise-service-management-service-with-rust/src/routes/admin.rs",
    import.meta.url,
  ),
  "utf8",
);

describe("webhook events", () => {
  it("offers every event the service lets a webhook subscribe to", () => {
    const list = /const EVENTS: \[&str; \d+\] = \[([^\]]*)\]/.exec(admin)?.[1];
    const service = [...(list ?? "").matchAll(/"([^"]+)"/g)].map((m) => m[1]!);
    expect(service).toContain("case.satisfaction.low");
    expect([...WEBHOOK_EVENTS].sort()).toEqual(service.sort());
  });
});
