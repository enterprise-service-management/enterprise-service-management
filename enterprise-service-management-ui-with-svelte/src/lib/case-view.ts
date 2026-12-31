// Who is offered what on a case. The service decides; this only avoids
// offering what it would refuse.

import { words } from "./format.js";
import { PAGE_SIZE } from "./paging.js";
import type {
  CaseDetail,
  InboxEntry,
  Me,
  Priority,
  Relation,
  Status,
  Task,
} from "./api/types.js";

/** Mirrors `Status::may_become` in domain/src/case.rs. */
const NEXT: Record<Status, Status[]> = {
  new: ["in_progress", "waiting", "resolved", "cancelled"],
  in_progress: ["waiting", "resolved", "cancelled"],
  waiting: ["in_progress", "resolved", "cancelled"],
  resolved: ["in_progress", "closed"],
  closed: [],
  rejected: [],
  cancelled: [],
};

export function statusChoices(found: CaseDetail, me: Me): Status[] {
  const next = NEXT[found.status];
  if (found.can_work) return next;
  if (found.requester !== me.sub) return [];
  return next.filter(
    (s) =>
      s === "cancelled" ||
      (found.status === "resolved" && (s === "in_progress" || s === "closed")),
  );
}

/** Valid next statuses for an owning-department agent triaging inline. */
export function triageStatusChoices(status: Status): Status[] {
  return NEXT[status];
}

/** Whether the caller's department owns the case and it can still be triaged inline. */
export function canInlineTriage(
  row: { department: string; status: Status },
  me: Me | null,
): boolean {
  return Boolean(
    me &&
    me.departments.includes(row.department) &&
    NEXT[row.status].length > 0,
  );
}

/** Pending mail and holds on linked cases are checked privately by the service. */
export function canRequestErasure(found: CaseDetail): boolean {
  return (
    found.legal_hold === false &&
    ["closed", "cancelled", "rejected"].includes(found.status)
  );
}

export const canComment = (found: CaseDetail, me: Me): boolean =>
  found.can_work || found.requester === me.sub;

export function taskDecisions(
  task: Task,
  requester: string | undefined,
  me: Me,
): ("done" | "approve" | "reject")[] {
  if (task.state !== "ready" || !me.departments.includes(task.department))
    return [];
  if (task.kind === "work") return ["done"];
  if (requester === me.sub || task.can_decide === false) return [];
  if (task.approver && !task.can_decide) return [];
  return ["approve", "reject"];
}

/** A finished case keeps its priority, so the targets it was measured against stand. */
export const canReprioritise = (status: Status): boolean =>
  !["resolved", "closed", "rejected", "cancelled"].includes(status);

/** Only what differs from the case is sent; `null` when nothing does. */
export function assignmentChange(
  found: { assignee?: string | null; priority: Priority },
  assignee: string,
  priority: Priority,
): { assignee?: string; priority?: Priority } | null {
  const change: { assignee?: string; priority?: Priority } = {};
  const who = assignee.trim();
  if (who !== (found.assignee ?? "")) change.assignee = who;
  if (priority !== found.priority) change.priority = priority;
  return Object.keys(change).length > 0 ? change : null;
}

export const RELATIONS: Record<Relation, string> = {
  relates_to: "relates to",
  caused_by: "was caused by",
  duplicate_of: "is a duplicate of",
  resolved_by: "was resolved by",
};

/** One link as seen from the case `id`: the sentence, split around the other case. */
export function linkView(link: CaseDetail["links"][number], id: string) {
  const forward = link.from_case === id;
  return {
    before: forward ? `This case ${RELATIONS[link.relation]}` : "",
    other: forward ? link.to_case : link.from_case,
    removePath:
      forward && link.can_unlink
        ? `/links/${link.to_case}/${link.relation}`
        : null,
    label: `Case ${forward ? link.to_number : link.from_number}`,
    after: forward ? "" : `${RELATIONS[link.relation]} this case`,
  };
}

export interface CaseFilter {
  status: string;
  queue: string;
  kind?: string;
  /** Raised by the caller. */
  mine: boolean;
  /** Assigned to the caller: their work. */
  assigned?: boolean;
}

/** The query of one page of the list, as shown in the address bar. */
export function listQuery(filter: CaseFilter, page: number): string {
  const query = new URLSearchParams();
  if (filter.status) query.set("status", filter.status);
  if (filter.queue) query.set("queue", filter.queue);
  if (filter.kind) query.set("kind", filter.kind);
  if (filter.mine) query.set("mine", "true");
  if (filter.assigned) query.set("assigned", "true");
  if (page > 1) query.set("page", String(page));
  return query.size ? `?${query}` : "";
}

/** The service request for that page: one row more than shown, to know whether another follows. */
export function listPath(filter: CaseFilter, page: number): string {
  const query = new URLSearchParams(listQuery(filter, 1));
  query.set("limit", String(PAGE_SIZE + 1));
  if (page > 1) query.set("offset", String((page - 1) * PAGE_SIZE));
  return `/cases?${query}`;
}

/** Compact Halo-style record code, e.g. IN-000042 or RQ-000001. */
export function caseCode(kind: string | undefined, number: number): string {
  const prefix =
    kind === "incident"
      ? "IN"
      : kind === "problem"
        ? "PR"
        : kind === "change"
          ? "CH"
          : "RQ";
  return `${prefix}-${String(number).padStart(6, "0")}`;
}

export interface CaseStage {
  key: string;
  label: string;
  state: "finished" | "in-progress" | "waiting" | "error";
}

/** Stages for the horizontal case progress pipeline. */
export function caseStages(status: Status): CaseStage[] {
  if (status === "rejected" || status === "cancelled") {
    return [
      { key: "new", label: "Triage", state: "finished" },
      { key: "in_progress", label: "In Progress", state: "finished" },
      {
        key: status,
        label: status === "rejected" ? "Rejected" : "Cancelled",
        state: "error",
      },
    ];
  }
  const stages: { key: Status; label: string }[] = [
    { key: "new", label: "Triage" },
    {
      key: status === "waiting" ? "waiting" : "in_progress",
      label: status === "waiting" ? "Waiting" : "In Progress",
    },
    { key: "resolved", label: "Resolved" },
    { key: "closed", label: "Closed" },
  ];
  const order: Record<Status, number> = {
    new: 0,
    in_progress: 1,
    waiting: 1,
    resolved: 2,
    closed: 3,
    rejected: 3,
    cancelled: 3,
  };
  const active = order[status];
  return stages.map((s, idx) => ({
    key: s.key,
    label: s.label,
    state:
      idx < active ? "finished" : idx === active ? "in-progress" : "waiting",
  }));
}

/** One or two uppercase initials for an avatar badge. */
export function initials(name: string | undefined): string {
  const parts = (name ?? "").trim().split(/\s+/).filter(Boolean);
  if (parts.length === 0) return "?";
  if (parts.length === 1) return parts[0]!.slice(0, 2).toUpperCase();
  return `${parts[0]![0]}${parts[1]![0]}`.toUpperCase();
}

/** Operational safety risk band for likelihood × severity (1..25). */
export function hazardBand(
  score: number,
): "low" | "moderate" | "high" | "critical" {
  if (score <= 4) return "low";
  if (score <= 9) return "moderate";
  if (score <= 15) return "high";
  return "critical";
}

/** Inbox text uses only the event and its recorded state. */
export function notificationText({
  kind,
  state,
}: Pick<InboxEntry, "kind" | "state">): string {
  switch (kind) {
    case "case.created":
      return "Case opened";
    case "case.assigned":
      return "Assigned to you";
    case "case.commented":
      return "New public comment";
    case "case.mentioned":
      return "Mentioned you in a note";
    case "case.status_changed":
      return `Status changed to ${words(state ?? "").toLowerCase()}`;
    case "case.priority_changed":
      return `Priority changed to ${words(state ?? "").toLowerCase()}`;
    case "task.ready":
      return "Work ready for your department";
    case "approval.ready":
      return "Approval ready for your department";
    case "sla.warning":
    case "sla.breach": {
      const target = state === "response" ? "Response" : "Resolution";
      return `${target} target ${kind === "sla.warning" ? "approaching" : "breached"}`;
    }
    default:
      return "Case updated";
  }
}
