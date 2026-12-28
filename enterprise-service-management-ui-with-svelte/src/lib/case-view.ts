// Who is offered what on a case. The service decides; this only avoids
// offering what it would refuse.

import type { CaseDetail, Me, Status, Task } from "./api/types.js";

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
