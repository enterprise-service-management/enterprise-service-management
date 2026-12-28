import { describe, expect, it } from "vitest";
import {
  evaluate,
  fieldProblems,
  initialValues,
} from "../../src/lib/form-view";
import type { Field } from "../../src/lib/api/types";

const fields: Field[] = [
  { key: "drives", label: "Drives", kind: "boolean" },
  {
    key: "reg",
    label: "Registration",
    kind: "text",
    when: [{ field: "drives", op: "eq", value: true }],
  },
  {
    key: "bay",
    label: "Bay",
    kind: "text",
    when: [{ field: "reg", op: "contains", value: "ab" }],
  },
  { key: "seats", label: "Seats", kind: "number" },
];

describe("catalogue form", () => {
  it("sends booleans and numbers typed, and leaves blanks out", () => {
    const { data } = evaluate(fields, { ...initialValues(fields), seats: "3" });
    expect(data).toEqual({ drives: false, seats: 3 });
  });
  it("shows a conditional field only when its condition holds", () => {
    expect(
      evaluate(fields, initialValues(fields)).visible.map((f) => f.key),
    ).toEqual(["drives", "seats"]);
    const on = evaluate(fields, { drives: true, reg: "AB1", bay: "4" });
    expect(on.data).toEqual({ drives: true, reg: "AB1", bay: "4" });
  });
  it("never sends a hidden field, nor lets it reveal another", () => {
    const off = evaluate(fields, { drives: false, reg: "AB1", bay: "4" });
    expect(off.data).toEqual({ drives: false });
    expect(off.visible.map((f) => f.key)).toEqual(["drives", "seats"]);
  });
  it("sends text that is not a number for the service to refuse", () => {
    expect(evaluate(fields, { seats: "lots" }).data["seats"]).toBe("lots");
  });
  it("splits a 422 into field problems", () => {
    expect(
      fieldProblems(
        "reg: is required; extra: not a field of this form",
        fields,
      ),
    ).toEqual({
      byField: { reg: "is required" },
      other: ["extra: not a field of this form"],
    });
  });
});
