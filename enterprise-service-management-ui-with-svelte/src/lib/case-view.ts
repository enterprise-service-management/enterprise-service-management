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

export const PAGE_SIZE = 50;

export interface CaseFilter {
  status: string;
  queue: string;
  mine: boolean;
}

/** The query of one page of the list, as shown in the address bar. */
export function listQuery(filter: CaseFilter, page: number): string {
  const query = new URLSearchParams();
  if (filter.status) query.set("status", filter.status);
  if (filter.queue) query.set("queue", filter.queue);
  if (filter.mine) query.set("mine", "true");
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

export function pageNumber(value: string | null): number {
  const page = Number(value);
  return Number.isSafeInteger(page) && page >= 1 && page <= 100_000 ? page : 1;
}
