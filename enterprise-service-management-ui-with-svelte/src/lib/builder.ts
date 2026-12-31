// What the no-code editors hold, and the request bodies made from it.

import type {
  Calendar,
  Field,
  FieldKind,
  Priority,
  RoutingRule,
  Step,
} from "./api/types.js";
import type { Condition, Operator } from "./rules.js";

export type ValueType = "text" | "number" | "boolean";

export interface ConditionDraft {
  field: string;
  op: Operator;
  type: ValueType;
  value: string;
}

export interface StepDraft {
  key: string;
  title: string;
  department: string;
  kind: "work" | "approval";
  approver: string;
  /** Comma-separated subject ids for a pool/quorum approval. */
  approvers: string;
  /** Required distinct approvals (`>= 1`). */
  quorum: string;
  depends_on: string[];
  when: ConditionDraft[];
  due_hours: string;
}

export interface FieldDraft {
  key: string;
  label: string;
  kind: FieldKind;
  required: boolean;
  /** One per line. */
  options: string;
  when: ConditionDraft[];
}

export interface RuleDraft {
  when: ConditionDraft[];
  queue: string;
  priority: Priority | "";
}

export interface ItemDraft {
  key: string;
  name: string;
  department: string;
  description: string;
  secondary_name: string;
  secondary_description: string;
  /** Translations the item had when loaded, so that emptying one is sent. */
  translated?: ("secondary_name" | "secondary_description")[];
  kind: string;
  workflow_key: string;
  priority: Priority;
  active: boolean;
  form: FieldDraft[];
  routing: RuleDraft[];
}

export const emptyCondition = (): ConditionDraft => ({
  field: "",
  op: "eq",
  type: "text",
  value: "",
});

export const emptyStep = (): StepDraft => ({
  key: "",
  title: "",
  department: "",
  kind: "work",
  approver: "",
  approvers: "",
  quorum: "",
  depends_on: [],
  when: [],
  due_hours: "",
});

export const emptyField = (): FieldDraft => ({
  key: "",
  label: "",
  kind: "text",
  required: false,
  options: "",
  when: [],
});

export const emptyRule = (): RuleDraft => ({
  when: [],
  queue: "",
  priority: "",
});

export const emptyItem = (): ItemDraft => ({
  key: "",
  name: "",
  department: "",
  description: "",
  secondary_name: "",
  secondary_description: "",
  kind: "request",
  workflow_key: "",
  priority: "normal",
  active: true,
  form: [],
  routing: [],
});

export function condition(draft: ConditionDraft): Condition {
  const op = draft.op;
  const type: ValueType =
    op === "gt" || op === "lt"
      ? "number"
      : op === "contains"
        ? "text"
        : draft.type;
  const number = Number(draft.value);
  const value =
    type === "boolean"
      ? draft.value === "true"
      : type === "number" &&
          draft.value.trim() !== "" &&
          Number.isFinite(number)
        ? number
        : draft.value;
  return { field: draft.field.trim(), op, value };
}

export function conditionDraft(c: Condition): ConditionDraft {
  const type =
    typeof c.value === "number"
      ? "number"
      : typeof c.value === "boolean"
        ? "boolean"
        : "text";
  return { field: c.field, op: c.op, type, value: String(c.value) };
}

const conditions = (drafts: ConditionDraft[]): Condition[] =>
  drafts.filter((d) => d.field.trim() !== "").map(condition);

export function workflowBody(key: string, name: string, drafts: StepDraft[]) {
  const keys = new Set(drafts.map((s) => s.key.trim()));
  const steps: Step[] = drafts.map((s) => {
    const hours = Number(s.due_hours);
    const pool = [
      ...new Set(
        s.approvers
          .split(",")
          .map((a) => a.trim())
          .filter(Boolean),
      ),
    ];
    const quorum = Number(s.quorum);
    return {
      key: s.key.trim(),
      title: s.title.trim(),
      department: s.department,
      kind: s.kind,
      ...(s.kind === "approval" && pool.length === 0 && s.approver.trim()
        ? { approver: s.approver.trim() }
        : {}),
      ...(s.kind === "approval" && pool.length > 0 ? { approvers: pool } : {}),
      ...(s.kind === "approval" &&
      s.quorum.trim() &&
      Number.isInteger(quorum) &&
      quorum >= 1
        ? { quorum }
        : {}),
      // A step removed or renamed since it was ticked is dropped.
      depends_on: s.depends_on.filter((d) => keys.has(d) && d !== s.key.trim()),
      when: conditions(s.when),
      due_hours:
        s.due_hours.trim() && Number.isInteger(hours) && hours >= 0
          ? hours
          : null,
    };
  });
  return { key: key.trim(), name: name.trim(), steps };
}

export const stepDraft = (s: Step): StepDraft => ({
  key: s.key,
  title: s.title,
  department: s.department,
  kind: s.kind ?? "work",
  approver: s.approver ?? "",
  approvers: (s.approvers ?? []).join(", "),
  quorum:
    s.quorum === null || s.quorum === undefined || s.quorum <= 1
      ? ""
      : String(s.quorum),
  depends_on: [...(s.depends_on ?? [])],
  when: (s.when ?? []).map(conditionDraft),
  due_hours:
    s.due_hours === null || s.due_hours === undefined
      ? ""
      : String(s.due_hours),
});

export function itemBody(draft: ItemDraft) {
  const form: Field[] = draft.form.map((f) => ({
    key: f.key.trim(),
    label: f.label.trim(),
    kind: f.kind,
    required: f.required,
    options:
      f.kind === "select"
        ? f.options
            .split("\n")
            .map((o) => o.trim())
            .filter(Boolean)
        : [],
    when: conditions(f.when),
  }));
  const routing: RoutingRule[] = draft.routing.map((r) => ({
    when: conditions(r.when),
    queue: r.queue.trim() || null,
    priority: r.priority || null,
  }));
  // Left out means "keep" to the service; "" clears what the item had.
  const translation = Object.fromEntries(
    (["secondary_name", "secondary_description"] as const)
      .map((field) => [field, draft[field].trim()] as const)
      .filter(([field, text]) => text || draft.translated?.includes(field)),
  );
  return {
    key: draft.key.trim(),
    name: draft.name.trim(),
    department: draft.department,
    description: draft.description,
    ...translation,
    kind: draft.kind.trim() || "request",
    workflow_key: draft.workflow_key || null,
    priority: draft.priority,
    active: draft.active,
    form,
    routing,
  };
}

export interface PolicyDraft {
  department: string;
  priority: Priority;
  response_minutes: number | null;
  resolve_minutes: number | null;
  warn_percent: number | null;
  working_hours: boolean;
  holidays: string;
  time_zone: string;
  start_hour: number | null;
  end_hour: number | null;
}

export function policyBody(d: PolicyDraft) {
  const calendar: Calendar | null = d.working_hours
    ? {
        time_zone: d.time_zone.trim(),
        holidays: [
          ...new Set(d.holidays.split(/[\s,]+/).filter(Boolean)),
        ].sort(),
        start_hour: d.start_hour ?? 0,
        end_hour: d.end_hour ?? 0,
      }
    : null;
  return {
    department: d.department,
    priority: d.priority,
    response_minutes: d.response_minutes ?? 0,
    resolve_minutes: d.resolve_minutes ?? 0,
    warn_percent: d.warn_percent ?? 80,
    calendar,
  };
}
