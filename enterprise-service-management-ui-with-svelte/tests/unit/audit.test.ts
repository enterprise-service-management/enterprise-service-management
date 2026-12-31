import { describe, expect, it } from "vitest";
import { auditActor, auditDetail, tailHash } from "../../src/lib/audit.js";

describe("audit log text", () => {
  it("says withheld for a redacted entry, and leaves others alone", () => {
    expect(auditActor("[restricted]")).toBe("Withheld");
    expect(auditActor("ada")).toBe("ada");
    expect(auditDetail({ redacted: true })).toBe(
      "Withheld: restricted department",
    );
    expect(auditDetail({ key: "it" })).toBe('{"key":"it"}');
  });

  it("does not call a withheld tail hash an empty chain", () => {
    expect(tailHash(null)).toMatch(/^Tail hash withheld/);
    expect(tailHash("")).toBe("(empty chain)");
    expect(tailHash("a1b2")).toBe("a1b2");
  });
});
