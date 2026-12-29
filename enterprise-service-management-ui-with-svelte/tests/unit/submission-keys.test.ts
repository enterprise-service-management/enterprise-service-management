import { expect, it } from "vitest";
import { submissionKeys } from "../../src/lib/api/client";

it("keeps retries separate across actions, edits, completed writes and pages", () => {
  const keys = submissionKeys();
  const body = { body: "Test" };
  const first = keys.forBody("comment", body);
  expect(first).toMatch(/^[0-9a-f]{32}$/);
  expect(keys.forBody("patch", body)).not.toBe(first);
  expect(keys.forBody("comment", { ...body })).toBe(first);
  expect(submissionKeys().forBody("comment", body)).not.toBe(first);
  keys.finish("comment");
  const next = keys.forBody("comment", body);
  expect(next).not.toBe(first);
  expect(keys.forBody("comment", { body: "Edited" })).not.toBe(next);
});
