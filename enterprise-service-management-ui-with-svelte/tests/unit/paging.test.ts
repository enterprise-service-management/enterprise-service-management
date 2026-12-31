import { describe, expect, it } from "vitest";
import { pageHref } from "../../src/lib/paging";

describe("page links", () => {
  it("keep the list's filters", () => {
    const search = new URLSearchParams("kind=laptop&site=HQ+2&page=2");
    expect(pageHref("/admin/assets", search, 3)).toBe(
      "/admin/assets?kind=laptop&site=HQ+2&page=3",
    );
    expect(pageHref("/admin/assets", search, 1)).toBe(
      "/admin/assets?kind=laptop&site=HQ+2",
    );
  });

  it("leave a plain first page plain", () => {
    expect(pageHref("/tasks", new URLSearchParams("page=2"), 1)).toBe("/tasks");
    expect(pageHref("/tasks", new URLSearchParams(), 2)).toBe("/tasks?page=2");
  });
});
