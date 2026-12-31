import { describe, expect, it } from "vitest";
import {
  assignmentChange,
  canInlineTriage,
  canReprioritise,
  canRequestErasure,
  caseCode,
  caseStages,
  hazardBand,
  initials,
  linkView,
  listPath,
  listQuery,
  notificationText,
  canComment,
  statusChoices,
  taskDecisions,
  triageStatusChoices,
} from "../../src/lib/case-view";
import { pageNumber } from "../../src/lib/paging";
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
  it("offers erasure only on terminal cases with an explicit clear hold state", () => {
    expect(canRequestErasure(found({ status: "closed" }))).toBe(false);
    expect(
      canRequestErasure(found({ status: "cancelled", legal_hold: true })),
    ).toBe(false);
    expect(
      canRequestErasure(found({ status: "resolved", legal_hold: false })),
    ).toBe(false);
    for (const status of ["closed", "cancelled", "rejected"] as const) {
      expect(canRequestErasure(found({ status, legal_hold: false }))).toBe(
        true,
      );
    }
  });
  it("offers nothing on a tasks-only answer", () => {
    expect(canComment(found({}), me)).toBe(false);
  });
  it("requires current permission for a named approval, even with a hidden requester", () => {
    const approval = task({ approver: "lead" });
    expect(taskDecisions(approval, undefined, me)).toEqual([]);
    approval.can_decide = true;
    expect(taskDecisions(approval, undefined, me)).toEqual([
      "approve",
      "reject",
    ]);
    expect(taskDecisions(approval, me.sub, me)).toEqual([]);
    approval.can_decide = false;
    expect(taskDecisions(approval, undefined, me)).toEqual([]);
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
    can_unlink: true,
    relation: "duplicate_of" as const,
  };

  it("keeps links to a target with task-only access read-only", () => {
    expect(linkView({ ...link, can_unlink: false }, "a").removePath).toBeNull();
  });

  it("reads the right way round from either end", () => {
    expect(linkView(link, "a")).toEqual({
      before: "This case is a duplicate of",
      other: "b",
      removePath: "/links/b/duplicate_of",
      label: "Case 2",
      after: "",
    });
    expect(linkView(link, "b")).toEqual({
      before: "",
      other: "a",
      removePath: null,
      label: "Case 1",
      after: "is a duplicate of this case",
    });
  });
});

describe("pages of cases", () => {
  const filter = { status: "new", queue: "", mine: true };

  it("keeps the filters in the address and asks for one row more", () => {
    expect(listQuery(filter, 1)).toBe("?status=new&mine=true");
    expect(listQuery({ ...filter, kind: "incident" }, 1)).toBe(
      "?status=new&kind=incident&mine=true",
    );
    expect(listQuery(filter, 3)).toBe("?status=new&mine=true&page=3");
    expect(listPath(filter, 3)).toBe(
      "/cases?status=new&mine=true&limit=51&offset=100",
    );
    expect(listPath({ status: "", queue: "", mine: false }, 1)).toBe(
      "/cases?limit=51",
    );
  });

  it("asks the service for the cases assigned to the caller", () => {
    const work = { status: "", queue: "", mine: false, assigned: true };
    expect(listQuery(work, 1)).toBe("?assigned=true");
    expect(listPath(work, 2)).toBe("/cases?assigned=true&limit=51&offset=50");
  });

  it("treats a nonsense page number as the first", () => {
    for (const bad of [null, "", "0", "-2", "1.5", "x", "1e99"])
      expect(pageNumber(bad)).toBe(1);
    expect(pageNumber("4")).toBe(4);
  });
});

describe("inbox", () => {
  it("names the event using its state at the time", () => {
    expect(
      notificationText({ kind: "case.status_changed", state: "in_progress" }),
    ).toBe("Status changed to in progress");
    expect(
      notificationText({ kind: "case.priority_changed", state: "urgent" }),
    ).toBe("Priority changed to urgent");
    expect(notificationText({ kind: "sla.warning", state: "response" })).toBe(
      "Response target approaching",
    );
    expect(notificationText({ kind: "sla.breach", state: "resolve" })).toBe(
      "Resolution target breached",
    );
    expect(notificationText({ kind: "approval.ready", state: null })).toBe(
      "Approval ready for your department",
    );
    expect(notificationText({ kind: "task.ready", state: null })).toBe(
      "Work ready for your department",
    );
    expect(notificationText({ kind: "case.assigned", state: null })).toBe(
      "Assigned to you",
    );
    expect(notificationText({ kind: "case.created", state: null })).toBe(
      "Case opened",
    );
    expect(notificationText({ kind: "unknown", state: null })).toBe(
      "Case updated",
    );
  });
});

describe("case workspace header and stages", () => {
  it("formats kind-prefixed codes, chevron stages and initials", () => {
    expect(caseCode("incident", 2997)).toBe("IN-002997");
    expect(caseCode("problem", 4)).toBe("PR-000004");
    expect(caseCode("change", 12)).toBe("CH-000012");
    expect(caseCode(undefined, 1)).toBe("RQ-000001");
    expect(caseStages("in_progress").map((s) => [s.label, s.state])).toEqual([
      ["Triage", "finished"],
      ["In Progress", "in-progress"],
      ["Resolved", "waiting"],
      ["Closed", "waiting"],
    ]);
    expect(caseStages("waiting").map((s) => [s.label, s.state])).toEqual([
      ["Triage", "finished"],
      ["Waiting", "in-progress"],
      ["Resolved", "waiting"],
      ["Closed", "waiting"],
    ]);
    expect(caseStages("rejected").at(-1)).toEqual({
      key: "rejected",
      label: "Rejected",
      state: "error",
    });
    expect(initials("Ada Lovelace")).toBe("AL");
    expect(initials("sam")).toBe("SA");
    expect(initials("")).toBe("?");
  });

  it("offers inline triage only for non-terminal cases in the caller's department", () => {
    expect(canInlineTriage({ department: "hr", status: "new" }, me)).toBe(true);
    expect(canInlineTriage({ department: "it", status: "new" }, me)).toBe(
      false,
    );
    expect(canInlineTriage({ department: "hr", status: "closed" }, me)).toBe(
      false,
    );
    expect(canInlineTriage({ department: "hr", status: "new" }, null)).toBe(
      false,
    );
    expect(triageStatusChoices("new")).toEqual([
      "in_progress",
      "waiting",
      "resolved",
      "cancelled",
    ]);
    expect(triageStatusChoices("closed")).toEqual([]);
    expect(hazardBand(4)).toBe("low");
    expect(hazardBand(9)).toBe("moderate");
    expect(hazardBand(12)).toBe("high");
    expect(hazardBand(20)).toBe("critical");
  });
});
