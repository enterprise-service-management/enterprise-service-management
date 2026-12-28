// A catalogue form: which fields show, and what is sent.

import type { Field } from "./api/types.js";
import { allHold, type FormData } from "./rules.js";

/** What the inputs hold, keyed by field. */
export type Values = Record<string, string | boolean | undefined>;

export const initialValues = (fields: Field[]): Values =>
  Object.fromEntries(
    fields.map((f) => [f.key, f.kind === "boolean" ? false : ""]),
  );

function dataFor(fields: Field[], values: Values): FormData {
  const data: [string, unknown][] = [];
  for (const field of fields) {
    const value = values[field.key];
    if (field.kind === "boolean") data.push([field.key, value === true]);
    else if (typeof value === "string" && value.trim() !== "") {
      const number = field.kind === "number" ? Number(value) : NaN;
      data.push([field.key, Number.isFinite(number) ? number : value]);
    }
  }
  return Object.fromEntries(data);
}

/**
 * The visible fields and the data to send. A hidden field's value is not sent,
 * so it cannot make another field visible: repeat until nothing changes.
 */
export function evaluate(
  fields: Field[],
  values: Values,
): { visible: Field[]; data: FormData } {
  let visible = fields;
  for (let round = 0; round <= fields.length; round++) {
    const data = dataFor(visible, values);
    const next = fields.filter((f) => allHold(f.when, data));
    if (
      next.length === visible.length &&
      next.every((f, i) => f === visible[i])
    )
      break;
    visible = next;
  }
  return { visible, data: dataFor(visible, values) };
}

/**
 * Splits a 422 such as `start: is required; laptop: does not apply` into
 * per-field messages and the rest.
 */
export function fieldProblems(
  detail: string,
  fields: Field[],
): { byField: Record<string, string>; other: string[] } {
  const known = new Set(fields.map((f) => f.key));
  const byField: Record<string, string> = {};
  const other: string[] = [];
  for (const part of detail.split("; ")) {
    const at = part.indexOf(": ");
    const key = at < 0 ? "" : part.slice(0, at);
    if (known.has(key)) byField[key] = part.slice(at + 2);
    else other.push(part);
  }
  return { byField, other };
}
