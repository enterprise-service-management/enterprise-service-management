// The same condition logic as the service's domain/src/rules.rs, so the form
// shows exactly the fields the service will accept.

export type Operator = "eq" | "ne" | "gt" | "lt" | "contains";

export interface Condition {
  field: string;
  op: Operator;
  value: unknown;
}

export type FormData = Record<string, unknown>;

/** Equality of JSON values. */
function same(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (
    typeof a !== "object" ||
    typeof b !== "object" ||
    a === null ||
    b === null
  )
    return false;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  const left = Object.entries(a);
  const right = b as Record<string, unknown>;
  return (
    left.length === Object.keys(right).length &&
    left.every(([k, v]) => Object.hasOwn(right, k) && same(v, right[k]))
  );
}

/** An absent field satisfies only `ne`. */
export function holds(condition: Condition, data: FormData): boolean {
  const present = Object.hasOwn(data, condition.field);
  const actual = data[condition.field];
  const { op, value } = condition;
  switch (op) {
    case "eq":
      return present && same(actual, value);
    case "ne":
      return !present || !same(actual, value);
    case "gt":
      return (
        typeof actual === "number" &&
        typeof value === "number" &&
        actual > value
      );
    case "lt":
      return (
        typeof actual === "number" &&
        typeof value === "number" &&
        actual < value
      );
    case "contains":
      return (
        typeof actual === "string" &&
        typeof value === "string" &&
        actual.toLowerCase().includes(value.toLowerCase())
      );
  }
}

export const allHold = (
  conditions: Condition[] | undefined,
  data: FormData,
): boolean => (conditions ?? []).every((c) => holds(c, data));
