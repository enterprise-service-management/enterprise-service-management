import { describe, expect, it } from "vitest";
import { allHold, holds, type Condition } from "../../src/lib/rules";

const c = (op: Condition["op"], value: unknown): Condition => ({
  field: "f",
  op,
  value,
});

// The cases of domain/src/rules.rs.
describe("conditions", () => {
  it("an absent field satisfies only ne", () => {
    for (const op of ["eq", "gt", "lt", "contains"] as const)
      expect(holds(c(op, 1), {})).toBe(false);
    expect(holds(c("ne", 1), {})).toBe(true);
  });
  it("compares by JSON type and value", () => {
    expect(holds(c("eq", true), { f: true })).toBe(true);
    expect(holds(c("eq", "1"), { f: 1 })).toBe(false);
    expect(holds(c("eq", { a: [1] }), { f: { a: [1] } })).toBe(true);
    expect(holds(c("ne", "a"), { f: "a" })).toBe(false);
  });
  it("orders numbers only", () => {
    expect(holds(c("gt", 1000), { f: 2000 })).toBe(true);
    expect(holds(c("gt", 1000), { f: "2000" })).toBe(false);
    expect(holds(c("lt", 5), { f: 5 })).toBe(false);
  });
  it("contains ignores case, strings only", () => {
    expect(holds(c("contains", "URGENT"), { f: "it is urgent" })).toBe(true);
    expect(holds(c("contains", "1"), { f: 1 })).toBe(false);
  });
  it("is true for no conditions", () => {
    expect(allHold([], {})).toBe(true);
    expect(allHold(undefined, {})).toBe(true);
  });
});
