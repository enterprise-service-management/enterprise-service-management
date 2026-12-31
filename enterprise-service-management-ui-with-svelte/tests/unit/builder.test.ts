import { describe, expect, it } from "vitest";
import {
  condition,
  conditionDraft,
  emptyField,
  emptyItem,
  emptyRule,
  emptyStep,
  itemBody,
  policyBody,
  stepDraft,
  workflowBody,
} from "../../src/lib/builder";
import { itemDraft } from "../../src/lib/builder-item";

describe("editors", () => {
  it("types condition values", () => {
    expect(
      condition({ field: "n", op: "gt", type: "text", value: "5" }).value,
    ).toBe(5);
    expect(
      condition({ field: "b", op: "eq", type: "boolean", value: "false" })
        .value,
    ).toBe(false);
    expect(
      condition({ field: "t", op: "eq", type: "text", value: "5" }).value,
    ).toBe("5");
    expect(conditionDraft({ field: "b", op: "eq", value: true })).toEqual({
      field: "b",
      op: "eq",
      type: "boolean",
      value: "true",
    });
  });

  it("builds a workflow, dropping dependencies on missing steps", () => {
    const body = workflowBody(" on ", "Onboarding", [
      {
        ...emptyStep(),
        key: "a",
        title: "A",
        department: "hr",
        kind: "approval",
        approver: " lead ",
      },
      {
        ...emptyStep(),
        key: "b",
        title: "B",
        department: "it",
        depends_on: ["a", "gone", "b"],
        due_hours: "8",
      },
    ]);
    expect(body.key).toBe("on");
    const draft = stepDraft(body.steps[0]!);
    expect(draft.approver).toBe("lead");
    draft.kind = "work";
    expect(
      workflowBody("on", "Onboarding", [draft]).steps[0],
    ).not.toHaveProperty("approver");
    expect(body.steps[0]?.due_hours).toBeNull();
    expect(body.steps[1]).toMatchObject({
      depends_on: ["a"],
      due_hours: 8,
      when: [],
    });

    const quorumBody = workflowBody("po", "Purchase", [
      {
        ...emptyStep(),
        key: "board",
        title: "Finance board",
        department: "finance",
        kind: "approval",
        approvers: "fiona, felix, fiona, frank",
        quorum: "2",
      },
    ]);
    expect(quorumBody.steps[0]).toMatchObject({
      approvers: ["fiona", "felix", "frank"],
      quorum: 2,
    });
    expect(quorumBody.steps[0]).not.toHaveProperty("approver");
    const qDraft = stepDraft(quorumBody.steps[0]!);
    expect(qDraft.approvers).toBe("fiona, felix, frank");
    expect(qDraft.quorum).toBe("2");
  });

  it("builds a catalogue item with only the service's members", () => {
    const body = itemBody({
      ...emptyItem(),
      key: "laptop",
      name: "Laptop",
      department: "it",
      form: [
        {
          ...emptyField(),
          key: "os",
          label: "OS",
          kind: "select",
          options: "mac\n\n linux ",
        },
      ],
      routing: [emptyRule()],
    });
    expect(body.form[0]?.options).toEqual(["mac", "linux"]);
    expect(body.routing).toEqual([{ when: [], queue: null, priority: null }]);
    expect(body.workflow_key).toBeNull();
    expect(Object.keys(body).sort()).toEqual([
      "active",
      "department",
      "description",
      "form",
      "key",
      "kind",
      "name",
      "priority",
      "routing",
      "workflow_key",
    ]);
    const bilingual = itemBody({
      ...emptyItem(),
      key: "help",
      name: "Help",
      secondary_name: " Cymorth ",
      secondary_description: " Cymorth TG ",
      department: "it",
    });
    expect(bilingual).toMatchObject({
      secondary_name: "Cymorth",
      secondary_description: "Cymorth TG",
    });
  });

  it("says that a translation was cleared, not merely left out", () => {
    const loaded = itemDraft({
      key: "help",
      name: "Help",
      department: "it",
      department_name: "IT",
      description: "",
      secondary_name: "Cymorth",
      secondary_description: "Cymorth TG",
      kind: "request",
      form: [],
      routing: [],
      workflow_key: null,
      priority: "normal",
      active: true,
    });
    const body = itemBody({
      ...loaded,
      secondary_name: "",
      secondary_description: " ",
    });
    expect(body).toMatchObject({
      secondary_name: "",
      secondary_description: "",
    });
  });

  it("leaves the calendar null unless working hours are chosen", () => {
    const draft = {
      department: "it",
      priority: "high" as const,
      response_minutes: 30,
      resolve_minutes: 240,
      warn_percent: 75,
      working_hours: false,
      holidays: "2027-05-03, 2027-01-01\n2027-05-03",
      time_zone: "Europe/London",
      start_hour: 9,
      end_hour: 17,
    };
    expect(policyBody(draft).calendar).toBeNull();
    expect(policyBody({ ...draft, working_hours: true }).calendar).toEqual({
      holidays: ["2027-01-01", "2027-05-03"],
      time_zone: "Europe/London",
      start_hour: 9,
      end_hour: 17,
    });
  });
});
