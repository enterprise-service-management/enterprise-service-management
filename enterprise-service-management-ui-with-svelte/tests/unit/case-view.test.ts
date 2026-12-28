import { describe, expect, it } from "vitest";
import {
  assignmentChange,
  canReprioritise,
  linkView,
  canComment,
  statusChoices,
  taskDecisions,
} from "../../src/lib/case-view";
import type { CaseDetail, Me, Task } from "../../src/lib/api/types";

const me: Me = { sub: "ann", tenant: "t", departments: ["hr"], admin: false };
const found = (over: Partial<CaseDetail>): CaseDetail => ({
  id: "1",
  number: 1,
  status: "resolved",
  priority: "normal",
  department: "it",
  restricted: false,
  subject: "s",
  tasks: [],
  comments: [],
  links: [],
  assets: [],
  can_work: false,
  ...over,
});
const task = (over: Partial<Task>): Task => ({
  case_id: "1",
  key: "k",
  title: "T",
  department: "hr",
  kind: "approval",
  state: "ready",
  due_at: null,
  completed_by: null,
  note: null,
  ...over,
});

describe("case actions", () => {
  it("lets a requester reopen, close or cancel only", () => {
    expect(statusChoices(found({ requester: "ann" }), me)).toEqual([
      "in_progress",
      "closed",
    ]);
    expect(
      statusChoices(found({ requester: "ann", status: "new" }), me),
    ).toEqual(["cancelled"]);
    expect(statusChoices(found({ requester: "bob" }), me)).toEqual([]);
  });
  it("offers nothing on a tasks-only answer", () => {
    expect(canComment(found({}), me)).toBe(false);
  });
  it("offers decisions to the task's department, never on one's own request", () => {
    expect(taskDecisions(task({}), "bob", me)).toEqual(["approve", "reject"]);
    expect(taskDecisions(task({}), "ann", me)).toEqual([]);
    expect(taskDecisions(task({ kind: "work" }), "ann", me)).toEqual(["done"]);
    expect(taskDecisions(task({ department: "it" }), "bob", me)).toEqual([]);
    expect(taskDecisions(task({ state: "pending" }), "bob", me)).toEqual([]);
  });
});

describe("assignment", () => {
  const found = { assignee: null, priority: "normal" as const };

  it("sends only what differs, and nothing when nothing does", () => {
    expect(assignmentChange(found, "  ", "normal")).toBeNull();
    expect(assignmentChange(found, " sam ", "normal")).toEqual({
      assignee: "sam",
    });
    expect(assignmentChange({ ...found, assignee: "sam" }, "", "high")).toEqual(
      { assignee: "", priority: "high" },
    );
  });

  it("keeps the priority of a finished case", () => {
    expect(canReprioritise("in_progress")).toBe(true);
    for (const status of [
      "resolved",
      "closed",
      "rejected",
      "cancelled",
    ] as const)
      expect(canReprioritise(status)).toBe(false);
  });
});

describe("links", () => {
  const link = {
    from_case: "a",
    to_case: "b",
    from_number: 1,
    to_number: 2,
    relation: "duplicate_of" as const,
  };

  it("reads the right way round from either end", () => {
    expect(linkView(link, "a")).toEqual({
      before: "This case is a duplicate of",
      other: "b",
      label: "Case 2",
      after: "",
    });
    expect(linkView(link, "b")).toEqual({
      before: "",
      other: "a",
      label: "Case 1",
      after: "is a duplicate of this case",
    });
  });
});
