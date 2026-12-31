// Holds the stand-in to the service's contract: a write must be an operation in
// the service's openapi.json, and its body must fit that operation's schema.
import { readFileSync } from "node:fs";

const contract = JSON.parse(
  readFileSync(
    new URL(
      "../../../../enterprise-service-management-service-with-rust/openapi.json",
      import.meta.url,
    ),
    "utf8",
  ),
);

// What the service accepts and openapi.json does not yet say, read from the
// service's sources. Drop each entry once openapi.json says it.
const optionalText = { type: ["string", "null"] };
/** `ArticleInput` and `ArticleUpdate`: src/routes/knowledge.rs. */
const article = {
  review_due_at: optionalText,
  secondary_title: optionalText,
  secondary_body: optionalText,
};
const unlisted = {
  ArticleInput: article,
  ArticleUpdate: article,
  // src/routes/admin.rs.
  CatalogueInput: {
    secondary_name: optionalText,
    secondary_description: optionalText,
  },
  // EVENTS in src/routes/admin.rs.
  WebhookInput: {
    events: {
      type: "array",
      minItems: 1,
      items: {
        type: "string",
        enum: [
          "case.created",
          "case.status_changed",
          "case.satisfaction.low",
          "task.completed",
          "sla.escalated",
          "approval.decided",
        ],
      },
    },
  },
};

/** Keywords checked below, and ones that constrain nothing checked here. */
const known = new Set([
  "$ref",
  "additionalProperties",
  "allOf",
  "anyOf",
  "const",
  "default",
  "description",
  "enum",
  "example",
  "format",
  "items",
  "maxItems",
  "maxLength",
  "maximum",
  "minItems",
  "minLength",
  "minProperties",
  "minimum",
  "oneOf",
  "properties",
  "required",
  "type",
]);

const kindOf = (value) =>
  value === null
    ? "null"
    : Array.isArray(value)
      ? "array"
      : Number.isInteger(value)
        ? "integer"
        : typeof value;

function resolve(schema) {
  if (!schema.$ref) return schema;
  const name = schema.$ref.replace("#/components/schemas/", "");
  const found = contract.components.schemas[name];
  if (!found) throw new Error(`openapi.json: no schema ${schema.$ref}`);
  const extra = unlisted[name];
  return extra
    ? { ...found, properties: { ...found.properties, ...extra } }
    : found;
}

/** Why `value` does not fit `given`, one line each. */
function problems(given, value, at) {
  const schema = resolve(given);
  for (const key of Object.keys(schema)) {
    if (!known.has(key))
      throw new Error(`openapi.json: the mock does not check "${key}"`);
  }
  const out = [];
  const say = (what) => out.push(`${at}: ${what}`);
  const kind = kindOf(value);
  if (schema.type) {
    const types = [schema.type].flat();
    const fits =
      types.includes(kind) || (kind === "integer" && types.includes("number"));
    if (!fits) return [`${at}: is ${kind}, not ${types.join(" or ")}`];
  }
  if (schema.enum && !schema.enum.includes(value))
    say(`${JSON.stringify(value)} is not one of ${schema.enum.join(", ")}`);
  if ("const" in schema && value !== schema.const) say("is not the constant");
  for (const part of schema.allOf ?? []) out.push(...problems(part, value, at));
  for (const choice of ["anyOf", "oneOf"]) {
    if (
      schema[choice] &&
      !schema[choice].some((part) => problems(part, value, at).length === 0)
    )
      say(`fits none of ${choice}`);
  }
  if (kind === "string") {
    const length = [...value].length;
    if (length < (schema.minLength ?? 0)) say("is too short");
    if (length > (schema.maxLength ?? Infinity)) say("is too long");
  }
  if (kind === "integer" || kind === "number") {
    if (value < (schema.minimum ?? -Infinity)) say("is too small");
    if (value > (schema.maximum ?? Infinity)) say("is too large");
  }
  if (kind === "array") {
    if (value.length < (schema.minItems ?? 0)) say("has too few items");
    if (value.length > (schema.maxItems ?? Infinity)) say("has too many items");
    if (schema.items)
      value.forEach((item, i) =>
        out.push(...problems(schema.items, item, `${at}[${i}]`)),
      );
  }
  if (kind === "object") {
    const keys = Object.keys(value);
    if (keys.length < (schema.minProperties ?? 0)) say("has too few fields");
    for (const key of schema.required ?? []) {
      if (!(key in value)) say(`"${key}" is missing`);
    }
    for (const key of keys) {
      const own = schema.properties?.[key];
      if (own) out.push(...problems(own, value[key], `${at}.${key}`));
      else if (schema.additionalProperties === false)
        say(`unknown field "${key}"`);
    }
  }
  return out;
}

/** The operation's path in the contract: the one with the most fixed segments. */
function operation(method, path) {
  const parts = path.split("/");
  let best;
  for (const [template, item] of Object.entries(contract.paths)) {
    const wanted = template.split("/");
    if (wanted.length !== parts.length || !item[method]) continue;
    const fixed = wanted.filter((w) => !w.startsWith("{")).length;
    const fits = wanted.every((w, i) => w.startsWith("{") || w === parts[i]);
    if (fits && (!best || fixed > best.fixed))
      best = { fixed, found: item[method] };
  }
  return best?.found;
}

/** How the service would refuse this write, or `null`. */
export function refusal(method, path, body) {
  const found = operation(method.toLowerCase(), path);
  if (!found)
    return {
      status: 501,
      detail: `mock: the service has no ${method} ${path}`,
    };
  const wanted = found.requestBody;
  if (!wanted) return null;
  if (body === null && !wanted.required) return null;
  const schema = wanted.content["application/json"]?.schema;
  if (!schema) return null;
  const wrong = problems(schema, body, "body");
  return wrong.length
    ? { status: 422, detail: `mock: ${method} ${path}: ${wrong.join("; ")}` }
    : null;
}
