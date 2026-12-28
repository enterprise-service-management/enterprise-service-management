// Who is offered what on a case. The service decides; this only avoids
// offering what it would refuse.

import type {
  CaseDetail,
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
  // No one approves their own request.
  return requester === me.sub ? [] : ["approve", "reject"];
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
    label: `Case ${forward ? link.to_number : link.from_number}`,
    after: forward ? "" : `${RELATIONS[link.relation]} this case`,
  };
}
