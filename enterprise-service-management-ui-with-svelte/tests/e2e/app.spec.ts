import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

const API = `http://localhost:${Number(process.env.PW_PORT ?? 4193) + 1}`;
const CASE = "11111111-1111-1111-1111-111111111111";
const RESTRICTED = "22222222-2222-2222-2222-222222222222";

/** Fails the test on any Content Security Policy violation. */
let violations: string[] = [];
test.beforeEach(({ page }) => {
  violations = [];
  page.on("console", (m) => {
    if (m.text().includes("Content Security Policy")) violations.push(m.text());
  });
});
test.afterEach(async ({ request }) => {
  expect(violations).toEqual([]);
  // A write the service would refuse fails the test, even if the page hides it.
  const refused = await (await request.get(`${API}/__refused`)).json();
  expect(refused).toEqual([]);
});

/** Asks for a link, then opens what the email would have held. */
async function signIn(page: Page, email = "ada@example.org") {
  await openLink(page, email);
  await expect(
    page.getByRole("heading", { level: 1, name: "Service portal" }),
  ).toBeVisible();
}

async function openLink(page: Page, email: string) {
  await page.goto("/signin");
  await page.getByLabel("Email address").fill(email);
  await page.getByRole("button", { name: "Send sign-in link" }).click();
  await expect(page.getByText("Check your email")).toBeVisible();
  const { last } = await (await page.request.get(`${API}/__identity`)).json();
  expect(last).toMatchObject({
    email,
    return_url: new URL(page.url()).origin,
  });
  await page.goto(`/verify?token=${last.link}`);
  return last.link as string;
}

test("magic link: the cookie is hidden from scripts, the link works once, sign out revokes", async ({
  page,
}) => {
  await page.goto("/cases");
  await expect(page).toHaveURL(/\/signin$/);

  const link = await openLink(page, "ada@example.org");
  await expect(
    page.getByRole("heading", { level: 1, name: "Service portal" }),
  ).toBeVisible();
  const cookies = await page.context().cookies();
  expect(cookies.map((c) => c.name).sort()).toEqual([
    "__Host-mxi_csrf",
    "__Host-mxi_session",
  ]);
  for (const cookie of cookies) {
    expect(cookie).toMatchObject({
      httpOnly: true,
      secure: true,
      sameSite: "Lax",
    });
  }
  expect(await page.evaluate(() => document.cookie)).toBe("");

  const before = await (await page.request.get(`${API}/__identity`)).json();
  await page.getByRole("button", { name: "Sign out" }).click();
  await expect(page).toHaveURL(/\/signin$/);
  expect(await page.context().cookies()).toEqual([]);
  const after = await (await page.request.get(`${API}/__identity`)).json();
  expect(after.revoked).toBe(before.revoked + 1);

  await page.goto(`/verify?token=${link}`);
  await expect(page.getByRole("alert")).toContainText(
    "not valid or has expired",
  );
});

test("a session the service will not accept says so", async ({ page }) => {
  await openLink(page, "nobody@example.org");
  await expect(page.getByRole("alert")).toContainText("Sign in again");
});

test("OpenID Connect: sign in with PKCE, and out at the provider too", async ({
  page,
}) => {
  await page.goto("/signin");
  await page.getByRole("link", { name: "Sign in with Test provider" }).click();
  await expect(
    page.getByRole("heading", { level: 1, name: "Service portal" }),
  ).toBeVisible();
  const names = (await page.context().cookies()).map((c) => c.name);
  expect(names).toEqual(["__Host-mxi_oidc"]);
  await page.goto("/cases");
  await expect(page.getByText("Laptop please")).toBeVisible();

  await page.getByRole("button", { name: "Sign out" }).click();
  await expect(page).toHaveURL(/\/signin$/);
  const state = await (await page.request.get(`${API}/__identity`)).json();
  expect(state.providerSignOuts).toBe(1);
  expect(await page.context().cookies()).toEqual([]);
});

test("a callback nobody started is refused", async ({ page }) => {
  await page.goto("/signin/oidc/callback?code=x&state=y");
  await expect(page).toHaveURL(/\/signin\?error=oidc$/);
  await expect(page.getByRole("alert")).toContainText("did not succeed");
});

test("the stand-in service refuses unknown writes and bodies off contract", async ({
  request,
}) => {
  const post = (path: string, data: unknown) =>
    request.post(`${API}${path}`, {
      headers: { authorization: "Bearer admin-token" },
      data: data as object,
    });
  // Not in the contract at all.
  expect((await post("/api/nothing-here", {})).status()).toBe(501);
  // In the contract, but nothing in the stand-in answers it.
  expect((await post("/api/compliance/rotate-secrets", {})).status()).toBe(501);
  const handoff = await post("/api/channels/chat/handoff", {
    catalogue_key: "starter",
    transcript: [{ role: "user", text: "x" }],
  });
  expect(handoff.status()).toBe(422);
  expect((await handoff.json()).detail).toContain('unknown field "transcript"');
  expect((await post(`/api/cases/${CASE}/presence`, {})).status()).toBe(422);
  const refused = await (await request.get(`${API}/__refused`)).json();
  expect(refused).toHaveLength(4);
});

test("the proxy refuses cross-site writes and paths outside the API", async ({
  page,
}) => {
  await signIn(page);
  const cross = await page.request.post("/api/proxy/api/assist", {
    headers: { origin: "https://evil.example" },
    data: { message: "x" },
  });
  expect(cross.status()).toBe(403);
  for (const path of ["scim/v2/Users", "api/channels/email"]) {
    expect((await page.request.get(`/api/proxy/${path}`)).status()).toBe(404);
  }
});

test("the proxy tells the service the browser's address, not what it claims", async ({
  page,
  request,
}) => {
  await signIn(page);
  const claim = {
    "x-forwarded-for": "203.0.113.9",
    "x-real-ip": "203.0.113.9",
  };
  await page.evaluate(async (headers) => {
    await fetch("/api/proxy/api/departments?claimed", { headers });
    await fetch("/api/proxy/api/channels/chat/handoff", {
      method: "POST",
      headers: { ...headers, "content-type": "application/json" },
      body: JSON.stringify({
        catalogue_key: "starter",
        messages: [{ sender: "user", text: "x" }],
      }),
    });
  }, claim);
  const all = (await (await request.get(`${API}/__addresses`)).json()) as {
    path: string;
    forwardedFor: string | null;
    realIp: string | null;
  }[];
  for (const path of ["/api/departments", "/api/channels/chat/handoff"]) {
    const last = all.filter((a) => a.path === path).at(-1);
    expect(last?.forwardedFor, path).toMatch(/^(127\.0\.0\.1|::1)$/);
    expect(last?.realIp, path).toBeNull();
  }
});

test("the assistant suggests and takes feedback", async ({ page }) => {
  await signIn(page);
  await page.getByLabel("What do you need help with?").fill("password");
  await page.getByRole("button", { name: "Ask" }).click();
  await page.getByRole("button", { name: "Yes, it helped" }).click();
  await expect(page.getByText("Thank you for the feedback.")).toBeVisible();
});

test("a request form hides fields, does not send them, and shows 422 problems", async ({
  page,
  request,
}) => {
  await signIn(page);
  await page.getByRole("link", { name: "New starter" }).click();
  const reg = page.getByLabel("Vehicle registration");
  await expect(reg).toHaveCount(0);
  await page.getByLabel("Will they drive to work?").check();
  await reg.fill("AB12 CDE");
  await page.getByLabel("Will they drive to work?").uncheck();
  await page.getByRole("button", { name: "Submit request" }).click();
  await expect(page.getByRole("alert")).toContainText(
    "Start date (required): is required".replace(" (required)", ""),
  );
  await page.getByLabel("Start date").fill("2027-02-01");
  await page.getByRole("button", { name: "Submit request" }).click();
  await expect(page).toHaveURL(new RegExp(`/cases/${CASE}$`));
  const seen = (await (await request.get(`${API}/__seen`)).json()) as {
    path: string;
    body: { form: unknown };
  }[];
  expect(
    seen.filter((s) => s.path === "/api/requests").at(-1)?.body.form,
  ).toEqual({ drives: false, start: "2027-02-01" });
});

test("the portal reuses the submission key when the first response is lost", async ({
  page,
}) => {
  await signIn(page);
  await page.getByRole("link", { name: "New starter" }).click();
  await page.getByLabel("Start date").fill("2027-02-01");
  const submit = page.getByRole("button", { name: "Submit request" });
  const endpoint = "**/api/proxy/api/requests";
  await page.route(
    endpoint,
    async (route) => {
      const accepted = await route.fetch();
      expect(accepted.status()).toBe(200);
      await route.fulfill({ status: 502, json: { detail: "Lost response" } });
    },
    { times: 1 },
  );
  await submit.click();
  await expect(page.getByRole("alert")).toContainText("Lost response");
  const next = page.waitForResponse(endpoint);
  await submit.click();
  expect((await next).headers()["idempotent-replayed"]).toBe("true");
  await expect(page).toHaveURL(new RegExp(`/cases/${CASE}$`));
});

test("a rate refusal reaches the request form with its retry delay", async ({
  page,
}) => {
  await signIn(page);
  await page.getByRole("link", { name: "New starter" }).click();
  await page.getByLabel("Summary (optional)").fill("Rate limited");
  const sent = page.waitForResponse("**/api/proxy/api/requests");
  await page.getByRole("button", { name: "Submit request" }).click();
  expect((await sent).headers()["retry-after"]).toBe("15");
  await expect(page.getByRole("alert")).toContainText(
    "Try again in 15 seconds.",
  );
});

test("a case offers its actions; a tasks-only restricted case does not", async ({
  page,
}) => {
  await signIn(page);
  await page.goto(`/cases/${CASE}`);
  await expect(page.getByText("[RQ-000001]")).toBeVisible();
  await expect(page.getByLabel("Case progress")).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Approve: Approve laptop" }),
  ).toBeVisible();
  await expect(
    page.getByText("Named approver is lead. You can decide on their behalf."),
  ).toBeVisible();
  await page.getByText("Who can see this case", { exact: true }).click();
  await expect(
    page.getByText("Owning department it: full access and may work the case."),
  ).toBeVisible();
  await expect(page.getByText(/ada covers lead in it until/)).toBeVisible();
  await expect(page.getByText("(internal note)")).toBeVisible();
  await page.getByLabel("Note for Approve laptop").fill("Private draft");
  await page.getByRole("link", { name: "Case 2" }).click();
  await expect(page.getByLabel("Note for Set up account")).toHaveValue("");
  await expect(page.getByText("This is a restricted case.")).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Mark done: Set up account" }),
  ).toBeVisible();
  await expect(page.getByRole("heading", { name: "Comments" })).toHaveCount(0);
});

test("email delivery is explicit and unavailable for internal notes", async ({
  page,
}) => {
  await signIn(page);
  await page.route(`**/api/proxy/api/cases/${CASE}`, async (route) => {
    const response = await route.fetch();
    await route.fulfill({
      response,
      json: { ...(await response.json()), channel: "email", can_email: true },
    });
  });
  await page.goto(`/cases/${CASE}`);
  const email = page.getByLabel("Email this comment to the requester");
  const internal = page.getByLabel("Internal note, hidden from the requester");
  await expect(email).not.toBeChecked();
  await email.check();
  await internal.check();
  await expect(email).toBeDisabled();
  await expect(email).not.toBeChecked();
  await internal.uncheck();
  await email.check();
  await page.getByLabel("Add a comment").fill("Public reply");
  const sent = page.waitForRequest(`**/api/proxy/api/cases/${CASE}/comments`);
  await page
    .getByRole("button", { name: "Add comment and queue email" })
    .click();
  await expect(
    page.getByText("Comment added and email queued for delivery."),
  ).toBeVisible();
  expect((await sent).postDataJSON()).toEqual({
    body: "Public reply",
    internal: false,
    email_reply: true,
  });
  await expect(email).not.toBeChecked();
});

/** The presence posts the service has been sent. */
async function presencePosts(page: Page): Promise<{ activity: string }[]> {
  const seen = (await (await page.request.get(`${API}/__seen`)).json()) as {
    path: string;
    body: { activity: string };
  }[];
  return seen
    .filter((s) => s.path === `/api/cases/${CASE}/presence`)
    .map((s) => s.body);
}

test("typing a comment does not send a presence post for each key", async ({
  page,
}) => {
  await signIn(page);
  const before = (await presencePosts(page)).length;
  await page.goto(`/cases/${CASE}`);
  await expect
    .poll(async () => (await presencePosts(page)).length)
    .toBe(before + 1);
  const comment = page.getByLabel("Add a comment");
  await comment.pressSequentially("Forty characters of an ordinary comment.");
  await expect
    .poll(async () => (await presencePosts(page)).at(-1)?.activity)
    .toBe("replying");
  await page.waitForLoadState("networkidle");
  expect((await presencePosts(page)).slice(before)).toEqual([
    { activity: "viewing" },
    { activity: "replying" },
  ]);
});

test("presence stops when the tab is hidden or the person is inactive", async ({
  page,
}) => {
  await page.clock.install();
  await signIn(page);
  const before = (await presencePosts(page)).length;
  const posts = async () => (await presencePosts(page)).length - before;
  /** Lets the page's timers run, then any request they started arrive. */
  const pass = async (time: string) => {
    await page.clock.runFor(time);
    await page.waitForTimeout(300);
    return posts();
  };
  await page.goto(`/cases/${CASE}`);
  await expect.poll(posts).toBe(1);
  await page.clock.runFor("00:20");
  await expect.poll(posts).toBe(2);

  // Left alone, the page stops asking: a request renews the sign-in session.
  const idle = await pass("05:00");
  expect(await pass("10:00")).toBe(idle);

  await page.mouse.move(100, 100);
  await expect.poll(posts).toBe(idle + 1);

  const show = (hidden: boolean) =>
    page.evaluate((value) => {
      Object.defineProperty(document, "hidden", {
        configurable: true,
        get: () => value,
      });
      document.dispatchEvent(new Event("visibilitychange"));
    }, hidden);
  await show(true);
  expect(await pass("01:00")).toBe(idle + 1);
  await show(false);
  await expect.poll(posts).toBe(idle + 2);
});

test("My Work lists the cases assigned to the agent, not those they raised", async ({
  page,
}) => {
  await signIn(page);
  await page.goto("/cases");
  await expect(page.getByRole("link", { name: "Laptop please" })).toBeVisible();
  const asked = page.waitForRequest(/\/api\/proxy\/api\/cases\?/);
  await page.getByRole("link", { name: "My Work" }).click();
  const query = new URL((await asked).url()).searchParams;
  expect(query.get("assigned")).toBe("true");
  expect(query.has("mine")).toBe(false);
  await expect(page).toHaveURL(/\/cases\?assigned=true$/);
  await expect(page.getByLabel("Assigned to me")).toBeChecked();
  await expect(page.getByLabel("Only my requests")).not.toBeChecked();
  // Applying another filter keeps it.
  await page.getByLabel("Queue").fill("it");
  await page.getByRole("button", { name: "Apply filters" }).click();
  await expect(page).toHaveURL(/queue=it&assigned=true$/);
  // The command palette goes to the same list.

  await page.keyboard.press("ControlOrMeta+k");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await palette.getByRole("button", { name: "My Work" }).click();
  await expect(page).toHaveURL(/\/cases\?assigned=true$/);
});

test("an agent triages a case inline from the case list", async ({
  page,
  request,
}) => {
  await signIn(page);
  await page.goto("/cases");
  await page.getByRole("button", { name: "Take case 1" }).click();
  await expect(page.getByText("Case 1 updated.")).toBeVisible();
  await page.getByLabel("Priority for case 1").selectOption("high");
  await page.getByLabel("Status for case 1").selectOption("in_progress");
  await expect
    .poll(async () => {
      const seen = await (await request.get(`${API}/__seen`)).json();
      return seen
        .filter(
          (s: { method: string; path: string }) =>
            s.method === "PATCH" && s.path === `/api/cases/${CASE}`,
        )
        .slice(-3)
        .map((s: { body: unknown }) => s.body);
    })
    .toEqual([
      { assignee: "ada" },
      { priority: "high" },
      { status: "in_progress" },
    ]);
  // Reset mock case state so later tests see the initial values.
  await page.getByLabel("Priority for case 1").selectOption("normal");
});

test("an agent takes a case and raises its priority", async ({
  page,
  request,
}) => {
  await signIn(page);
  await page.goto(`/cases/${CASE}`);
  await expect(page.locator('#assignee-users option[value="sam"]')).toHaveText(
    "Sam Taylor",
  );
  const save = page.getByRole("button", { name: "Save assignment" });
  await expect(save).toBeDisabled();
  await page.getByRole("button", { name: "Assign to me" }).click();
  await page.getByLabel("Priority").selectOption("urgent");
  await save.click();
  await expect
    .poll(async () => {
      const seen = await (await request.get(`${API}/__seen`)).json();
      return seen.findLast((s: { method: string }) => s.method === "PATCH")
        ?.body;
    })
    .toEqual({ assignee: "ada", priority: "urgent" });
});

test("an agent inserts a macro and resolves with a note", async ({
  page,
  request,
}) => {
  await signIn(page);
  await page.goto("/cases/44444444-4444-4444-4444-444444444444");
  await page.getByLabel("Canned response").selectOption("m1");
  await page.getByRole("button", { name: "Insert macro" }).click();
  await expect(page.getByLabel("Add a comment")).toHaveValue(
    "Your password has been reset. Please sign in again.",
  );
  await page.getByRole("button", { name: "Resolve with note" }).click();
  await expect
    .poll(async () => {
      const seen = await (await request.get(`${API}/__seen`)).json();
      return seen.findLast((s: { method: string }) => s.method === "PATCH")
        ?.body;
    })
    .toEqual({
      status: "resolved",
      resolution_note: "Your password has been reset. Please sign in again.",
    });
});

test("an agent declares a major incident and broadcasts to linked children", async ({
  page,
  request,
}) => {
  await signIn(page);
  await page.goto("/cases/44444444-4444-4444-4444-444444444444");
  await page.getByRole("button", { name: "Declare major incident" }).click();
  await expect(page.getByText("Major incident", { exact: true })).toBeVisible();
  await page
    .getByLabel("Broadcast update to linked child cases")
    .fill("Service restored.");
  await page.getByLabel("Also resolve eligible linked child cases").check();
  await page.getByRole("button", { name: "Broadcast update" }).click();
  await expect(
    page.getByText("Broadcast sent to 1 linked case (1 resolved)."),
  ).toBeVisible();
  await expect
    .poll(async () => {
      const seen = await (await request.get(`${API}/__seen`)).json();
      return seen.findLast((s: { path: string }) =>
        s.path.endsWith("/broadcast"),
      )?.body;
    })
    .toEqual({ body: "Service restored.", resolve_children: true });
  // Reset major_incident flag on the shared mock case.
  await page.getByRole("button", { name: "Clear major incident" }).click();
});

test("an agent records a safety hazard assessment on an incident", async ({
  page,
}) => {
  await signIn(page);
  await page.goto("/cases/44444444-4444-4444-4444-444444444444");
  await page.getByLabel("Likelihood (1–5)").selectOption("4");
  await page.getByLabel("Severity (1–5)").selectOption("5");
  await page
    .getByLabel("Safety impact & mitigations (optional)")
    .fill("Backup generator sign-off needed.");
  await page.getByRole("button", { name: "Save hazard assessment" }).click();
  await expect(
    page.getByText("Safety hazard saved: 20/25 (critical)."),
  ).toBeVisible();
  await expect(page.getByText("Hazard 20/25 (critical)")).toBeVisible();
});

test("an administrator installs a department starter pack", async ({
  page,
}) => {
  await signIn(page);
  await page.goto("/admin");
  await page
    .getByRole("button", { name: "Install Legal, FOI & Statutory Complaints" })
    .click();
  await expect(
    page.getByText(
      "Installed Legal, FOI & Statutory Complaints: 1 department(s), 1 workflow(s), 3 catalogue item(s) added.",
    ),
  ).toBeVisible();
});

test("an agent links a case and attaches an asset", async ({
  page,
  request,
}) => {
  await signIn(page);
  await page.goto(`/cases/${CASE}`);
  await expect(page.getByRole("link", { name: "Case 2" })).toBeVisible();
  await page.getByLabel("Other case").selectOption({ label: "2: New starter" });
  await page.getByRole("button", { name: "Link case" }).click();
  await page.getByLabel("Asset tag").fill(" LT-1 ");
  await page.getByRole("button", { name: "Attach asset" }).click();
  await expect
    .poll(async () => {
      const seen = await (await request.get(`${API}/__seen`)).json();
      return seen
        .filter((s: { path: string }) => /\/(links|assets)$/.test(s.path))
        .map((s: { body: unknown }) => s.body);
    })
    .toEqual([{ to: RESTRICTED, relation: "relates_to" }, { tag: "LT-1" }]);
});

test("an agent can add associations but cannot remove them", async ({
  page,
}) => {
  await signIn(page, "sam@example.org");
  await page.goto(`/cases/${CASE}`);
  await expect(
    page.getByRole("button", { name: "Attach asset" }),
  ).toBeVisible();
  await expect(page.getByRole("button", { name: "Link case" })).toBeVisible();
  await expect(
    page.getByRole("button", { name: /^(Detach|Remove link)/ }),
  ).toHaveCount(0);
});

test("an owning administrator confirms removal of an outgoing link and an attachment", async ({
  page,
  request,
}) => {
  await signIn(page);
  await page.goto(`/cases/${CASE}`);
  const remove = page.getByRole("button", {
    name: "Remove link to Case 3 (is a duplicate of)",
  });
  await expect(
    page.getByRole("button", { name: /Remove link to Case 2/ }),
  ).toHaveCount(0);
  page.once("dialog", (dialog) => dialog.dismiss());
  await remove.click();
  await expect(page.getByRole("link", { name: "Case 3" })).toBeVisible();
  page.once("dialog", (dialog) => dialog.accept());
  await remove.click();
  await expect(page.getByRole("link", { name: "Case 3" })).toHaveCount(0);
  await expect(page.getByRole("link", { name: "Case 2" })).toBeVisible();
  page.once("dialog", (dialog) => dialog.accept());
  await page.getByRole("button", { name: "Detach LT-1" }).click();
  await expect(page.getByText("No assets attached.")).toBeVisible();
  const seen = await (await request.get(`${API}/__seen`)).json();
  expect(
    seen.filter(
      (s: { path: string; method: string }) =>
        s.method === "DELETE" && s.path.startsWith(`/api/cases/${CASE}/`),
    ),
  ).toEqual([
    {
      method: "DELETE",
      path: `/api/cases/${CASE}/links/33333333-3333-3333-3333-333333333333/duplicate_of`,
      body: null,
    },
    { method: "DELETE", path: `/api/cases/${CASE}/assets/as1`, body: null },
  ]);
});

test("saving a change window counts the overlaps it does not describe", async ({
  page,
}) => {
  await signIn(page);
  // Read once, not fetched inside the route: the page reloads the case after
  // saving, and a fetch still in flight when the test ends fails it.
  const found = await (
    await page.request.get(`/api/proxy/api/cases/${CASE}`)
  ).json();
  await page.route(`**/api/proxy/api/cases/${CASE}`, (route) =>
    route.fulfill({ json: { ...found, kind: "change" } }),
  );
  await page.goto(`/cases/${CASE}`);
  await page.getByLabel("Planned start (UTC)").fill("2027-01-05T09:00");
  await page.getByLabel("Planned end (UTC)").fill("2027-01-05T10:00");
  await page.getByRole("button", { name: "Save change window" }).click();
  await expect(
    page.getByText("0 freeze conflict(s), 3 shared-asset overlap(s)."),
  ).toBeVisible();
  await expect(
    page.getByText("2 of them are changes you cannot see"),
  ).toBeVisible();
  await expect(page.getByRole("link", { name: /Patch LT-1/ })).toBeVisible();
});

test("retention requires confirmation and only lists managed departments", async ({
  page,
}) => {
  await signIn(page);
  await page.goto("/admin");
  const team = page.getByLabel("Retention department");
  await expect(team.locator("option")).toHaveCount(1);
  await expect(team).toHaveValue("it");
  const days = page.getByLabel("Retention days");
  const save = page.getByRole("button", { name: "Save retention" });
  await days.fill("30");
  page.once("dialog", (dialog) => dialog.dismiss());
  await save.click();
  await expect(page.getByText("After 30 days")).toHaveCount(0);
  page.once("dialog", (dialog) => dialog.accept());
  await save.click();
  await expect(page.getByText("After 30 days")).toBeVisible();
  await days.fill("0");
  page.once("dialog", (dialog) => dialog.accept());
  await save.click();
  await expect(page.getByText("After 30 days")).toHaveCount(0);
});

test("a hold blocks erasure and the administrator confirms the case number", async ({
  page,
}) => {
  await signIn(page);
  const id = "33333333-3333-3333-3333-333333333333";
  await page.goto(`/cases/${CASE}`);
  await expect(
    page.getByRole("button", { name: "Place legal hold" }),
  ).toBeVisible();
  const erase = page.getByText("Erase this case", { exact: true });
  await expect(erase).toHaveCount(0);
  await page.goto(`/cases/${id}`);
  await page.getByRole("button", { name: "Place legal hold" }).click();
  await expect(
    page.getByText("A legal hold protects", { exact: false }),
  ).toBeVisible();
  await expect(erase).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Detach LT-1" })).toHaveCount(
    0,
  );
  page.once("dialog", (dialog) => dialog.accept());
  await page.getByRole("button", { name: "Release legal hold" }).click();
  await expect(page.getByRole("button", { name: "Detach LT-1" })).toBeVisible();
  await erase.click();
  const number = page.getByLabel("Type 3 to confirm erasure");
  const submit = page.getByRole("button", { name: "Permanently erase case 3" });
  await number.fill("13");
  await expect(submit).toBeDisabled();
  await number.fill("3");
  const sent = page.waitForRequest(
    (req) =>
      req.method() === "POST" && req.url().endsWith(`/cases/${id}/erase`),
  );
  await submit.click();
  expect((await sent).postDataJSON()).toEqual({ number: 3 });
  await expect(page).toHaveURL(/\/cases$/);
});

test("an administrator registers and edits an asset", async ({
  page,
  request,
}) => {
  await signIn(page);
  await page.goto("/admin/assets");
  await expect(page.getByRole("rowheader", { name: "LT-1" })).toBeVisible();
  await page.getByLabel("Tag").fill("LT-2");
  await page.getByLabel("Name").fill("Laptop 2");
  await page.getByLabel("Kind", { exact: true }).fill("laptop");
  await page.getByRole("button", { name: "Add asset" }).click();
  await expect(page.getByRole("status")).toContainText('Asset "LT-2" added.');
  await page.getByRole("button", { name: "Edit LT-1" }).click();
  await page.getByLabel("Tag").fill("LT-1A");
  await page.getByLabel("Name").fill("Workstation 1");
  await page.getByLabel("Kind", { exact: true }).fill("desktop");
  await page.getByLabel("Owner (user id, optional)").fill("ada");
  await page.getByLabel("Site (optional)").fill("North Campus");
  await page
    .getByLabel("Physical access clearance (optional)")
    .fill("Escort required");
  await page.getByLabel("Maintenance mode (planned servicing window)").check();
  await page.getByLabel("Retired (cannot be attached to new cases)").check();
  await page.getByRole("button", { name: "Save asset" }).click();
  await expect(page.getByRole("status")).toContainText('Asset "LT-1A" saved.');
  await expect(page.getByRole("rowheader", { name: "LT-1A" })).toBeVisible();
  await expect(page.getByRole("cell", { name: "Retired" })).toBeVisible();
  await expect(page.getByRole("cell", { name: "North Campus" })).toBeVisible();
  await expect(
    page.getByRole("cell", { name: "Escort required" }),
  ).toBeVisible();
  await page.getByLabel("Filter site").fill("North Campus");
  await page.getByLabel("Filter maintenance").selectOption("true");
  await page.getByRole("button", { name: "Filter" }).click();
  await expect(page.getByRole("rowheader", { name: "LT-1A" })).toBeVisible();
  await page.getByRole("button", { name: "Cases for LT-1A" }).click();
  await expect(
    page.getByRole("link", { name: "Case 1: Laptop please" }),
  ).toBeVisible();
  const seen = await (await request.get(`${API}/__seen`)).json();
  expect(
    seen.findLast((s: { path: string }) => s.path === "/api/assets")?.body,
  ).toEqual({
    tag: "LT-2",
    name: "Laptop 2",
    kind: "laptop",
    owner: null,
    site: null,
    building: null,
    maintenance_window: null,
    access_clearance: null,
    maintenance_mode: false,
  });
  expect(
    seen.findLast(
      (s: { method: string; path: string }) =>
        s.method === "PUT" && s.path === "/api/assets/as1",
    )?.body,
  ).toEqual({
    tag: "LT-1A",
    name: "Workstation 1",
    kind: "desktop",
    owner: "ada",
    site: "North Campus",
    building: null,
    maintenance_window: null,
    access_clearance: "Escort required",
    maintenance_mode: true,
    retired: true,
  });
});

test("an inactive catalogue item can be seen, reactivated and deleted when unused", async ({
  page,
  request,
}) => {
  await signIn(page);
  await page.goto("/");
  await expect(
    page.getByRole("heading", { name: "Human resources" }),
  ).toBeVisible();
  await expect(page.getByText("Old item")).toHaveCount(0);
  await page.goto("/admin/catalogue");
  await expect(page.getByText("(Human resources), inactive")).toBeVisible();
  // ada is not in restricted hr, so Delete is not offered for hr items.
  await expect(
    page.getByRole("button", { name: "Delete Old item" }),
  ).toHaveCount(0);
  await page.getByRole("button", { name: "Edit Old item" }).click();
  await page.getByLabel("Active", { exact: true }).check();
  await page.getByRole("button", { name: "Save item" }).click();
  await expect(page.getByRole("status")).toContainText("Saved Old item.");
  page.once("dialog", (dialog) => dialog.accept());
  await page.getByRole("button", { name: "Delete Unused IT item" }).click();
  await expect(page.getByRole("status")).toContainText(
    "Deleted Unused IT item.",
  );
  await expect(
    page.getByRole("button", { name: "Delete Unused IT item" }),
  ).toHaveCount(0);
  const seen = await (await request.get(`${API}/__seen`)).json();
  expect(
    seen.findLast((s: { path: string }) => s.path === "/api/catalogue")?.body,
  ).toMatchObject({ key: "old", active: true });
  expect(seen).toEqual(
    expect.arrayContaining([
      expect.objectContaining({
        method: "DELETE",
        path: "/api/catalogue/unused-it",
      }),
    ]),
  );
});

test("an administrator adds, edits and removes a webhook", async ({
  page,
  request,
}) => {
  await signIn(page);
  await page.goto("/admin/webhooks");
  await page.getByLabel("Address (https)").fill("https://hr.example.org/in");
  await page.getByLabel("case.created").check();
  await page.getByRole("button", { name: "Add webhook" }).click();
  await expect(page.getByLabel("Signing secret")).toHaveValue("whsec_dGVzdA==");
  await page
    .getByRole("button", { name: "Edit https://erp.example.org/in" })
    .click();
  await expect(page.getByLabel("Signing secret")).toHaveCount(0);
  await page.getByLabel("Address (https)").fill("https://erp.example.org/v2");
  await page.getByLabel("case.status_changed").check();
  await page.getByRole("button", { name: "Save webhook" }).click();
  await expect(page.getByRole("status")).toContainText("Webhook saved.");
  await expect(
    page.getByRole("rowheader", { name: "https://erp.example.org/v2" }),
  ).toBeVisible();
  page.once("dialog", (dialog) => dialog.accept());
  await page
    .getByRole("button", { name: "Remove https://erp.example.org/v2" })
    .click();
  await expect(page.getByRole("status")).toContainText("Webhook removed.");
  const seen = await (await request.get(`${API}/__seen`)).json();
  expect(seen).toEqual(
    expect.arrayContaining([
      expect.objectContaining({
        method: "PUT",
        path: "/api/webhooks/w1",
        body: {
          url: "https://erp.example.org/v2",
          events: ["case.created", "case.status_changed"],
        },
      }),
      expect.objectContaining({
        method: "DELETE",
        path: "/api/webhooks/w1",
      }),
    ]),
  );
});

test("the case list is read a page at a time", async ({ page }) => {
  await signIn(page);
  await page.goto("/cases?queue=busy");
  const queue = page.getByLabel("Queue");
  await queue.fill("quiet");
  await page.getByRole("button", { name: "Apply filters" }).click();
  await expect(page).toHaveURL(/queue=quiet$/);
  await page.goBack();
  await expect(queue).toHaveValue("busy");
  const pages = page.getByRole("navigation", { name: "Pages of cases" });
  await expect(page.getByRole("link", { name: "Busy case 50" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Busy case 51" })).toHaveCount(0);
  await pages.getByRole("link", { name: "Next page" }).click();
  await expect(page).toHaveURL(/queue=busy&page=2$/);
  await expect(page.getByRole("link", { name: "Busy case 60" })).toBeVisible();
  await expect(pages.getByRole("link", { name: "Next page" })).toHaveCount(0);
  await pages.getByRole("link", { name: "Previous page" }).click();
  await expect(
    page.getByRole("link", { name: "Busy case 1", exact: true }),
  ).toBeVisible();
});

test("tasks, knowledge and assets offer only pages with results", async ({
  page,
}) => {
  await signIn(page);
  for (const [route, resource] of [
    ["tasks", "tasks"],
    ["knowledge", "knowledge"],
    ["admin/assets", "assets"],
  ] as const) {
    await page.route(`**/api/proxy/api/${resource}?*`, async (route) => {
      const query = new URL(route.request().url()).searchParams;
      const from = Number(query.get("offset"));
      const rows = Array.from({ length: 51 }, (_, i) => ({
        id: String(i),
        case_id: String(i),
        key: "work",
        kind: "work",
        department: "it",
        tag: String(i),
        title: `Record ${i + 1}`,
        name: `Record ${i + 1}`,
        body: "Article",
      }));
      await route.fulfill({
        json: rows.slice(from, from + Number(query.get("limit"))),
      });
    });
    await page.goto(`/${route}`);
    await expect(page.getByText("Record 50")).toBeVisible();
    await expect(page.getByText("Record 51")).toHaveCount(0);
    const next = page.getByRole("link", { name: "Next page" });
    await next.click();
    await expect(page.getByText("Record 51")).toBeVisible();
    await expect(next).toHaveCount(0);
    await page.getByRole("link", { name: "Previous page" }).click();
    await expect(page.getByText("Record 50")).toBeVisible();
  }
});

test("paging the asset register keeps its filters", async ({ page }) => {
  await signIn(page);
  await page.route("**/api/proxy/api/assets?*", async (route) => {
    const query = new URL(route.request().url()).searchParams;
    const from = Number(query.get("offset"));
    const rows = Array.from({ length: 120 }, (_, i) => ({
      id: String(i),
      tag: String(i),
      name: `${query.get("kind") ?? "any"} ${i + 1}`,
      kind: "laptop",
    }));
    await route.fulfill({
      json: rows.slice(from, from + Number(query.get("limit"))),
    });
  });
  await page.goto("/admin/assets?kind=laptop");
  const pages = page.getByRole("navigation", { name: "Pages of assets" });
  await pages.getByRole("link", { name: "Next page" }).click();
  await expect(page).toHaveURL(/\?kind=laptop&page=2$/);
  await expect(page.getByText("laptop 51", { exact: true })).toBeVisible();
  await pages.getByRole("link", { name: "Next page" }).click();
  await expect(page).toHaveURL(/\?kind=laptop&page=3$/);
  await pages.getByRole("link", { name: "Previous page" }).click();
  await expect(page).toHaveURL(/\?kind=laptop&page=2$/);
  await pages.getByRole("link", { name: "Previous page" }).click();
  await expect(page).toHaveURL(/\?kind=laptop$/);
});

test("agents can arrange, replace and revoke cover from tasks", async ({
  page,
}) => {
  await signIn(page);
  await page.goto("/tasks");
  await expect(page.getByText(/on behalf of lead/)).toBeVisible();
  await page.getByRole("link", { name: "Manage approval cover" }).click();
  await page.getByLabel("Deputy's subject id").fill("sam");
  await page.getByLabel("Start (leave blank for now)").fill("2098-12-01T09:00");
  await page.getByLabel("End", { exact: true }).fill("2098-12-12T17:00");
  await page.getByRole("button", { name: "Save cover" }).click();
  await expect(
    page.getByText(
      "sam covers it from 1 Dec 2098, 09:00 until 12 Dec 2098, 17:00.",
    ),
  ).toBeVisible();
  await page.getByLabel("Deputy's subject id").fill("lee");
  await page.getByLabel("End", { exact: true }).fill("2098-12-14T17:00");
  await page.getByRole("button", { name: "Replace cover" }).click();
  await expect(page.getByText("lee covers it from")).toBeVisible();
  await page.getByRole("button", { name: "Revoke cover for it" }).click();
  await expect(page.getByText("You have no cover arranged.")).toBeVisible();
});

test("the workflow builder publishes steps with dependencies", async ({
  page,
  request,
}) => {
  await signIn(page);
  await page.goto("/admin/workflows");
  await page.getByRole("button", { name: "Edit Onboarding" }).click();
  await page.getByLabel("Approver id (optional)").fill("lead");
  await page.getByRole("button", { name: "Add step" }).click();
  const step = page.getByRole("group", { name: "Step 2" });
  await step.getByLabel("Step key").fill("b");
  await step.getByLabel("Title").fill("Account");
  await step.getByLabel("Department").selectOption("it");
  await step.getByRole("checkbox", { name: "Approve" }).check();
  await page.getByRole("button", { name: "Publish workflow" }).click();
  await expect(page.getByText("Published on version 2.")).toBeVisible();
  const seen = (await (await request.get(`${API}/__seen`)).json()) as {
    path: string;
    body: { steps: unknown[] };
  }[];
  const steps = seen.filter((s) => s.path === "/api/workflows").at(-1)
    ?.body.steps;
  expect(steps?.[0]).toMatchObject({ approver: "lead" });
  expect(steps?.[1]).toMatchObject({ key: "b", depends_on: ["a"] });
});

test("navigation is a top bar behind a leftmost hamburger", async ({
  page,
}) => {
  await signIn(page, "sam@example.org");
  const menu = page.getByRole("button", { name: "Menu" });
  expect((await menu.boundingBox())!.x).toBeLessThan(40);
  await menu.click();
  await expect(page.getByRole("link", { name: "Cases" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Administration" })).toHaveCount(
    0,
  );
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+k");
  const dialog = page.getByRole("dialog", { name: "Command palette" });
  await expect(dialog).toBeVisible();
  await dialog.getByRole("searchbox").fill("Incidents");
  await dialog.getByRole("button", { name: /Incidents/ }).click();
  await expect(page).toHaveURL(/\/cases\?kind=incident$/);
});

test("personal notifications show new activity and link to the case", async ({
  page,
}) => {
  await signIn(page, "sam@example.org");
  await page.getByRole("link", { name: /Notifications.*1 unread/ }).click();
  await expect(
    page.getByRole("heading", { name: "Notifications" }),
  ).toBeVisible();
  await expect(page.getByText("New public comment")).toBeVisible();
  await expect(page.getByText("Unread", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: /Mark as read for case 1/ }).click();
  await expect(page.getByText("Notification marked as read.")).toBeVisible();
  await expect(
    page.getByRole("link", { name: "Notifications", exact: true }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Refresh" }).click();
  await expect(page.getByText("Notifications refreshed.")).toBeVisible();
  await expect(page.getByText("Read", { exact: true })).toBeVisible();
  await page.getByRole("link", { name: "Case 1", exact: true }).click();
  await expect(page).toHaveURL(new RegExp(`/cases/${CASE}$`));
});

test("cases, audit and documents show the service's answers, under a theme", async ({
  page,
}) => {
  await signIn(page);
  await expect(
    page.locator('link[href*="/assets/themes/"]').first(),
  ).toBeAttached();
  await page.goto("/cases");
  await expect(page.getByRole("link", { name: "Laptop please" })).toBeVisible();
  await page.goto("/insight");
  await expect(page.getByRole("cell", { name: "4.2 / 5 (5)" })).toBeVisible();
  await page.goto("/knowledge");
  await page.getByText("Reset your password (Information technology)").click();
  await page.getByRole("button", { name: "Edit Reset your password" }).click();
  await page
    .getByLabel("Published (visible to everyone and self-service)")
    .uncheck();
  await page.getByRole("button", { name: "Save article" }).click();
  await expect(page.getByRole("status")).toContainText(
    'Article "Reset your password" saved.',
  );
  await expect(
    page.getByText(
      "Reset your password (Information technology) — unpublished",
    ),
  ).toBeVisible();
  await page.goto("/audit");
  await expect(
    page.getByRole("cell", { name: "department.created" }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Verify the chain" }).click();
  await expect(
    page.getByText("The chain is intact: 1 entries checked."),
  ).toBeVisible();
  await page.getByRole("button", { name: "Fetch tail anchor" }).click();
  await expect(
    page.getByText("a1b2c3d4e5f60718293a4b5c6d7e8f90"),
  ).toBeVisible();
  await page.getByText("Subject access export (DSAR)").click();
  await page.getByLabel("Subject id").fill("bob");
  await page.getByRole("button", { name: "Run DSAR export" }).click();
  await expect(
    page.getByText(
      "Exported 1 visible case(s) for bob (3 audit events). Restricted departments not searched: hr, legal.",
    ),
  ).toBeVisible();
  await page.goto("/documents");
  await page.getByLabel("Document text").fill("Invoice No: INV-1");
  await page.getByRole("button", { name: "Extract fields" }).click();
  await expect(
    page.getByRole("cell", { name: "INV-1", exact: true }),
  ).toBeVisible();
});

test("the audit log says what it withholds about restricted departments", async ({
  page,
}) => {
  await page.route("**/api/proxy/api/audit", (route) =>
    route.fulfill({
      json: [
        {
          seq: 1,
          at_micros: 1798000000000000,
          actor: "[restricted]",
          action: "case.commented",
          subject: RESTRICTED,
          detail: { redacted: true },
          prev_hash: null,
          hash: null,
        },
      ],
    }),
  );
  await page.route("**/api/proxy/api/audit/anchor", (route) =>
    route.fulfill({
      json: {
        tenant: "acme",
        entries: 1,
        last_seq: 1,
        tail_hash: null,
        last_at_micros: 1798000000000000,
        anchored_at: "2027-01-01T00:00:00Z",
      },
    }),
  );
  await signIn(page);
  await page.goto("/audit");
  await expect(
    page.getByRole("cell", { name: "case.commented" }),
  ).toBeVisible();
  await expect(
    page.getByRole("cell", { name: "Withheld", exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("cell", { name: "Withheld: restricted department" }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Fetch tail anchor" }).click();
  const anchor = page.getByRole("region", { name: "Audit tail anchor" });
  await expect(anchor).toContainText("Tail hash withheld");
  await expect(anchor).not.toContainText("empty chain");
});

test("employees step through guided troubleshooting to a pre-filled request", async ({
  page,
}) => {
  await signIn(page);
  await page.goto("/knowledge");
  await page.getByRole("button", { name: "Start: VPN troubleshooter" }).click();
  await expect(page.getByText("Can you open external websites?")).toBeVisible();
  await page.getByRole("button", { name: "Yes", exact: true }).click();
  await expect(
    page.getByText("Still unable to connect after approving MFA?"),
  ).toBeVisible();
  await page.getByRole("link", { name: "Open pre-filled request" }).click();
  await expect(page).toHaveURL(
    /\/request\/starter\?.*subject=VPN\+troubleshooter/,
  );
  await expect(page.getByLabel("Summary (optional)")).toHaveValue(
    "VPN troubleshooter",
  );
});

test("an administrator manages scheduled requests and triggers due runs", async ({
  page,
}) => {
  await signIn(page);
  await page.goto("/admin/schedules");
  await expect(page.getByText("Quarterly access review")).toBeVisible();
  await page.getByLabel("Catalogue item").selectOption("starter");
  await page.getByLabel("Requester id").fill("ada");
  await page.getByLabel("Subject").fill("TLS certificate expiry");
  await page.getByLabel("Interval in days (blank = one-off expiry)").fill("");
  // The catalogue item's own questions are asked, hidden ones are not sent.
  await expect(page.getByLabel("Vehicle registration")).toHaveCount(0);
  await page.getByLabel("Start date (required)").fill("2027-02-01");
  await page.getByRole("button", { name: "Add schedule" }).click();
  await expect(page.getByRole("status")).toContainText(
    'Scheduled "TLS certificate expiry".',
  );
  const seen = (await (await page.request.get(`${API}/__seen`)).json()) as {
    path: string;
    body: { form: unknown };
  }[];
  expect(
    seen.filter((s) => s.path === "/api/schedules").at(-1)?.body.form,
  ).toEqual({ drives: false, start: "2027-02-01" });
  await expect(
    page.getByRole("rowheader", { name: "TLS certificate expiry" }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Run due schedules now" }).click();
  await expect(page.getByRole("status")).toContainText(
    "Opened 1 scheduled case(s).",
  );
});

test("failed and switched-off schedules are shown as such", async ({
  page,
}) => {
  const schedule = (
    id: string,
    subject: string,
    interval_days: number | null,
    last_run_at: string | null,
    active: boolean,
  ) => ({
    id,
    catalogue_key: "starter",
    subject,
    description: "",
    requester: "ada",
    interval_days,
    next_run_at: "2027-04-01T09:00:00Z",
    last_run_at,
    active,
  });
  await page.route("**/api/proxy/api/schedules", (route) =>
    route.fulfill({
      json: [
        schedule("a", "Still running", 30, null, true),
        schedule("b", "Refused recurring", 30, "2027-01-01T09:00:00Z", false),
        schedule("c", "Refused one-off", null, null, false),
        schedule("d", "Ran once", null, "2027-01-01T09:00:00Z", false),
      ],
    }),
  );
  await page.route("**/api/proxy/api/schedules/run", (route) =>
    route.fulfill({ json: { triggered: 1, failed: 2 } }),
  );
  await signIn(page);
  await page.goto("/admin/schedules");
  const row = (name: string) => page.getByRole("row", { name });
  await expect(
    row("Still running").getByRole("cell", { name: "Active", exact: true }),
  ).toBeVisible();
  for (const name of ["Refused recurring", "Refused one-off"]) {
    await expect(
      row(name).getByRole("cell", { name: "Switched off", exact: true }),
    ).toBeVisible();
    await expect(
      row(name).getByRole("cell", { name: "None", exact: true }),
    ).toBeVisible();
  }
  await expect(
    row("Ran once").getByRole("cell", { name: "Done", exact: true }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Run due schedules now" }).click();
  await expect(page.getByRole("status")).toContainText(
    "Opened 1 scheduled case(s).",
  );
  await expect(
    page.getByText("2 schedule(s) could not open a case."),
  ).toBeVisible();
});

test("an administrator registers a federation peer and sees the secret once", async ({
  page,
}) => {
  await signIn(page);
  await page.goto("/admin/federation");
  await expect(
    page.getByRole("rowheader", { name: "central-it" }),
  ).toBeVisible();
  await page.getByLabel("Peer key (lowercase slug)").fill("north-trust");
  await page.getByLabel("Partner name").fill("North Regional Trust");
  await page.getByLabel("Remote tenant id").fill("north");
  await page
    .getByLabel("Inbound default catalogue item")
    .selectOption("starter");
  await page.getByRole("button", { name: "Register peer" }).click();
  await expect(page.getByRole("status")).toContainText(
    'Registered federation peer "north-trust".',
  );
  await expect(
    page.getByText("generated-federation-secret-1234"),
  ).toBeVisible();
  await expect(
    page.getByRole("rowheader", { name: "north-trust" }),
  ).toBeVisible();
});

test("an agent inspects local triage suggestions on a case", async ({
  page,
}) => {
  await signIn(page);
  await page.goto(`/cases/${CASE}`);
  await page.getByText("Similar cases & suggestions (local)").click();
  await expect(
    page.getByRole("link", { name: "Case 3: Prior laptop provisioning" }),
  ).toBeVisible();
  await expect(
    page.getByText("Issued standard laptop from stock."),
  ).toBeVisible();
  await expect(
    page.getByRole("heading", { name: "Similar wording" }),
  ).toBeVisible();
  await expect(
    page.getByText("compares words, not meaning", { exact: false }),
  ).toBeVisible();
  await expect(
    page.getByRole("link", { name: "Case 4: Laptop for a new starter" }),
  ).toBeVisible();
});

test("no similar-wording list shows when the tenant has it off", async ({
  page,
}) => {
  await signIn(page);
  await page.route("**/api/proxy/api/cases/triage", async (route) => {
    const response = await route.fetch();
    await route.fulfill({
      response,
      json: {
        ...(await response.json()),
        semantic_enabled: false,
        semantic_duplicates: [],
      },
    });
  });
  await page.goto(`/cases/${CASE}`);
  await page.getByText("Similar cases & suggestions (local)").click();
  await expect(
    page.getByRole("heading", { name: "Similar visible cases" }),
  ).toBeVisible();
  await expect(
    page.getByRole("heading", { name: "Similar wording" }),
  ).toHaveCount(0);
});

test("an agent applies a runbook, inserts an @mention, and drafts a KB article", async ({
  page,
}) => {
  await signIn(page);
  await page.goto(`/cases/${CASE}`);
  await page.getByLabel("Operational runbook").selectOption("db-failover");
  await page.getByRole("button", { name: "Apply runbook" }).click();
  await expect(
    page.getByText('Applied runbook "db-failover" (1 steps added).'),
  ).toBeVisible();
  await page.getByLabel("Mention colleague").selectOption("sam");
  await page.getByRole("button", { name: "Insert @mention" }).click();
  await expect(page.getByLabel("Add a comment")).toHaveValue("@sam ");

  // On a closed case, the agent can draft an unpublished KB article from the resolution.
  await page.goto("/cases/33333333-3333-3333-3333-333333333333");
  await page
    .getByRole("button", { name: "Draft KB article from resolution" })
    .click();
  await expect(
    page.getByText(
      'Unpublished draft "Laptop please" saved to Knowledge Base for review.',
    ),
  ).toBeVisible();
});

test("an administrator sets fallback default SLAs and publishes a status notice", async ({
  page,
}) => {
  await signIn(page);
  await page.goto("/admin/sla");
  await page.getByLabel("Default priority").selectOption("urgent");
  await page.getByLabel("Default response minutes").fill("15");
  await page.getByLabel("Default resolution minutes").fill("120");
  await page.getByRole("button", { name: "Save default SLA" }).click();
  await expect(page.getByText("Fallback default SLA saved.")).toBeVisible();

  await page.goto("/admin/status");
  await expect(
    page.getByRole("rowheader", { name: "Planned VPN maintenance" }),
  ).toBeVisible();
  await page.getByLabel("Advisory title").fill("Payroll portal degraded");
  await page.getByLabel("Severity").selectOption("degraded");
  await page
    .getByLabel("Advisory message")
    .fill("Slow sign-in responses under investigation.");
  await page.getByRole("button", { name: "Publish advisory" }).click();
  await expect(
    page.getByRole("rowheader", { name: "Payroll portal degraded" }),
  ).toBeVisible();
});

test("an administrator authors a runbook and registers an external connector", async ({
  page,
}) => {
  await signIn(page);
  await page.goto("/admin/runbooks");
  await expect(
    page.getByRole("rowheader", { name: "db-failover" }),
  ).toBeVisible();
  await page.getByLabel("Runbook key (lowercase slug)").fill("cert-renew");
  await page.getByLabel("Runbook title").fill("TLS Certificate Renewal");
  await page.getByLabel("Owning department").selectOption("it");
  await page.getByRole("button", { name: "Save runbook" }).click();
  await expect(
    page.getByRole("rowheader", { name: "cert-renew" }),
  ).toBeVisible();

  await page.goto("/admin/connectors");
  await expect(
    page.getByRole("rowheader", { name: "erp-finance" }),
  ).toBeVisible();
  await page.getByLabel("Connector key (lowercase slug)").fill("workday-hris");
  await page.getByLabel("Display name").fill("Workday HRIS");
  await page.getByLabel("System kind").selectOption("hris");
  await page
    .getByLabel("Endpoint URL (HTTPS)")
    .fill("https://hris.example.org/hooks/esm");
  await page.getByRole("button", { name: "Register connector" }).click();
  await expect(page.getByText("generated-connector-secret-5678")).toBeVisible();
  await expect(
    page.getByRole("rowheader", { name: "workday-hris" }),
  ).toBeVisible();
});

test("a runbook step with due hours is saved", async ({ page, request }) => {
  await signIn(page);
  await page.goto("/admin/runbooks");
  await page.getByLabel("Runbook key (lowercase slug)").fill("db-restore");
  await page.getByLabel("Runbook title").fill("Database restore");
  await page.getByLabel("Owning department").selectOption("it");
  await page.getByLabel("Due hours (optional)").fill("4");
  await page.getByRole("button", { name: "Save runbook" }).click();
  await expect(page.getByRole("status")).toContainText(
    'Saved runbook "db-restore".',
  );
  const seen = (await (await request.get(`${API}/__seen`)).json()) as {
    path: string;
    body: { key?: string; steps: { due_hours: unknown }[] };
  }[];
  const sent = seen.filter((s) => s.path === "/api/runbooks").at(-1);
  expect(sent?.body.steps.map((s) => s.due_hours)).toEqual([4]);
});

test("staff views the change calendar and an administrator adds a freeze window", async ({
  page,
}) => {
  await signIn(page);
  await page.goto("/changes");
  await expect(
    page.getByRole("link", { name: "#1: Database minor upgrade" }),
  ).toBeVisible();
  await expect(
    page.getByRole("rowheader", { name: "Year-end accounting freeze" }),
  ).toBeVisible();
  await page.getByLabel("Freeze name").fill("Election night freeze");
  await page.getByLabel("Reason (optional)").fill("Critical public services");
  await page.getByRole("button", { name: "Add freeze window" }).click();
  await expect(
    page.getByRole("rowheader", { name: "Election night freeze" }),
  ).toBeVisible();
});

test("an administrator configures opt-in AI policy and local semantic deduplication", async ({
  page,
}) => {
  await signIn(page);
  await page.goto("/admin/ai");
  await page
    .getByLabel("Suggest open and past cases with similar wording")
    .check();
  await page.getByRole("button", { name: "Save wording setting" }).click();
  await expect(
    page.getByText("Enabled similar-wording suggestions."),
  ).toBeVisible();

  await page.getByLabel("Enable tenant-owned AI assistance").check();
  await page
    .getByLabel("OpenAI-compatible endpoint URL (HTTPS)")
    .fill("https://llm.example.org/v1/chat/completions");
  await page.getByLabel("Model identifier").fill("sovereign-llm-v1");
  await page.getByRole("button", { name: "Save AI policy" }).click();
  await expect(page.getByText("Saved tenant AI policy.")).toBeVisible();
});

test("cut-off AI output is marked as such, and an empty reply is an error", async ({
  page,
}) => {
  await signIn(page);
  await page.goto(`/cases/${CASE}`);
  await page.getByText("AI assist & guardrailed actions (opt-in)").click();
  const mode = page.getByLabel("Assistance mode");
  const run = page.getByRole("button", { name: "Run AI assist" });
  const output = page.getByText("AI Summary: Employee requires");
  const warning = page.getByText("This output is cut off");

  await mode.selectOption("draft_kb");
  await run.click();
  await expect(output).toBeVisible();
  await expect(warning).toBeVisible();

  await mode.selectOption("summary");
  await run.click();
  await expect(output).toBeVisible();
  await expect(warning).toHaveCount(0);

  // The stand-in refuses this one with 422 on purpose: not a contract refusal.
  await mode.selectOption("triage");
  await run.click();
  await expect(page.getByRole("alert")).toContainText(
    "The model returned no text.",
  );
  await expect(output).toHaveCount(0);
});

test("an agent manages attachments and approves an opt-in AI action on a case", async ({
  page,
}) => {
  await signIn(page);
  await page.goto(`/cases/${CASE}`);
  await page.getByText("Attachments", { exact: true }).click();
  await expect(
    page.getByRole("link", { name: "network-log.txt" }),
  ).toBeVisible();
  await page.getByText("AI assist & guardrailed actions (opt-in)").click();
  await page.getByRole("button", { name: "Run AI assist" }).click();
  await expect(
    page.getByText("AI Summary: Employee requires replacement laptop."),
  ).toBeVisible();
  await page.getByRole("button", { name: "Approve Set priority" }).click();
  await expect(page.getByText("AI action approved and applied.")).toBeVisible();
});

test("whoever proposed an AI action is not offered to approve it", async ({
  page,
}) => {
  const proposal = (id: string, proposed_by: string, rationale: string) => ({
    id,
    tool: "set_priority",
    arguments: { priority: "high" },
    rationale,
    proposed_by,
    status: "pending",
    decided_by: null,
    decided_at: null,
    created_at: "2027-01-04T10:10:00Z",
  });
  await page.route(`**/api/proxy/api/cases/${CASE}/ai/actions`, (route) =>
    route.fulfill({
      json: {
        items: [
          proposal("mine", "ada", "Proposed by me"),
          proposal("theirs", "sam", "Proposed by Sam"),
        ],
      },
    }),
  );
  await signIn(page);
  await page.goto(`/cases/${CASE}`);
  await page.getByText("AI assist & guardrailed actions (opt-in)").click();
  const row = (name: string) =>
    page.getByRole("listitem").filter({ hasText: name });
  const mine = row("Proposed by me");
  await expect(
    mine.getByRole("button", { name: "Reject Set priority" }),
  ).toBeVisible();
  await expect(mine).toContainText("a colleague must approve it");
  await expect(
    mine.getByRole("button", { name: "Approve Set priority" }),
  ).toHaveCount(0);
  const theirs = row("Proposed by Sam");
  await expect(
    theirs.getByRole("button", { name: "Approve Set priority" }),
  ).toBeVisible();
  await expect(theirs).not.toContainText("a colleague must approve it");
});

test("an unscanned attachment says so, and the page claims no more than that", async ({
  page,
}) => {
  await signIn(page);
  await page.goto(`/cases/${CASE}`);
  await page.getByText("Attachments", { exact: true }).click();
  const row = (name: string) =>
    page.getByRole("listitem").filter({ hasText: name });
  await expect(row("rota.csv")).toContainText("not scanned for malware");
  await expect(row("network-log.txt")).toContainText("scan: clean");
  await expect(
    page.getByText("A malware scan runs only where one is set up"),
  ).toBeVisible();
  await expect(page.getByText("and malware scan.")).toHaveCount(0);
});

test("the attachment note states the upload limit the service enforces", async ({
  page,
}) => {
  await signIn(page);
  await page.goto(`/cases/${CASE}`);
  await page.getByText("Attachments", { exact: true }).click();
  await expect(page.getByText("up to 1,499,000 bytes")).toBeVisible();
});

test("only an owning-department administrator is offered to delete an attachment", async ({
  page,
}) => {
  const listed = async () => {
    await page.goto(`/cases/${CASE}`);
    await page.getByText("Attachments", { exact: true }).click();
    await expect(
      page.getByRole("link", { name: "network-log.txt" }),
    ).toBeVisible();
    return page.getByRole("button", {
      name: "Delete attachment network-log.txt",
    });
  };
  // Sam uploaded the file and works in the department, but is no administrator.
  await signIn(page, "sam@example.org");
  await expect(await listed()).toHaveCount(0);
  await page.getByRole("button", { name: "Sign out" }).click();
  await expect(page).toHaveURL(/\/signin$/);
  await signIn(page);
  await expect(await listed()).toBeVisible();
});

test("an administrator authors and publishes a guided troubleshooting flow", async ({
  page,
}) => {
  await signIn(page);
  await page.goto("/admin/flows");
  await expect(
    page.getByRole("rowheader", { name: "vpn-check" }),
  ).toBeVisible();
  await page.getByLabel("Flow key (lowercase slug)").fill("printer-fix");
  await page.getByLabel("Flow title").fill("Printer troubleshooter");
  await page.getByLabel("Owning department").selectOption("it");
  await page.getByRole("button", { name: "Save flow" }).click();
  await expect(
    page.getByRole("rowheader", { name: "printer-fix" }),
  ).toBeVisible();
});

test("both Insight export links reach the service's export", async ({
  page,
}) => {
  await signIn(page);
  await page.goto("/insight");
  for (const [name, type] of [
    ["Export CSV", "text/csv"],
    ["Export JSON", "application/json"],
  ] as const) {
    const href = await page.getByRole("link", { name }).getAttribute("href");
    const answer = await page.evaluate(async (url) => {
      const response = await fetch(url);
      return [response.status, response.headers.get("content-type")];
    }, href!);
    expect(answer, name).toEqual([200, expect.stringContaining(type)]);
  }
});

test("an employee hands off a portal assistant conversation to a chat case", async ({
  page,
  request,
}) => {
  await signIn(page);
  await page.goto("/");
  await page
    .getByLabel("What do you need help with?")
    .fill("Need help resetting my account password");
  await page.getByRole("button", { name: "Ask" }).click();
  await expect(
    page.getByRole("heading", { name: "Hand off conversation to a case" }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Open chat case" }).click();
  await expect(page.getByText("Conversation handed off to")).toBeVisible();
  // The service requires `messages` of `{sender, text}` and refuses other names.
  const seen = (await (await request.get(`${API}/__seen`)).json()) as {
    path: string;
    body: unknown;
  }[];
  expect(
    seen.filter((s) => s.path === "/api/channels/chat/handoff").at(-1)?.body,
  ).toEqual({
    catalogue_key: "starter",
    subject: "Need help resetting my account password",
    messages: [
      { sender: "user", text: "Need help resetting my account password" },
      {
        sender: "assistant",
        text: "Suggested 1 article(s) and 0 service(s).",
      },
    ],
  });
});

test("clearing a review date and a translation says so to the service", async ({
  page,
}) => {
  await signIn(page);
  await page.goto("/knowledge");
  const open = async () => {
    await page
      .getByText("Reset your password (Information technology)")
      .click();
    await page
      .getByRole("button", { name: "Edit Reset your password" })
      .click();
  };
  const save = async () => {
    const sent = page.waitForRequest("**/api/proxy/api/knowledge/a1");
    await page.getByRole("button", { name: "Save article" }).click();
    const body = (await sent).postDataJSON();
    await expect(page.getByRole("status")).toContainText("saved.");
    return body;
  };
  await open();
  await page.getByLabel("Secondary title (optional)").fill("Ailosod");
  await page.getByLabel("Secondary text (optional)").fill("Y porth.");
  await page.getByLabel("Review due date (optional)").fill("2027-06-01");
  expect(await save()).toMatchObject({ secondary_title: "Ailosod" });

  await page.reload();
  await open();
  await page.getByLabel("Secondary title (optional)").fill("");
  await page.getByLabel("Secondary text (optional)").fill("");
  await page.getByLabel("Review due date (optional)").fill("");
  expect(await save()).toMatchObject({
    review_due_at: null,
    secondary_title: null,
    secondary_body: null,
  });
});

test("cases can be viewed on an accessible kanban board by status", async ({
  page,
}) => {
  await signIn(page);
  await page.goto("/cases");
  await page.getByRole("button", { name: "Board" }).click();
  await expect(
    page.getByRole("button", { name: "Board", pressed: true }),
  ).toBeVisible();
  const board = page.getByRole("region", { name: "Cases by status" });
  await expect(board.getByRole("heading", { name: /^New \(/ })).toBeVisible();
  await expect(
    board.getByRole("heading", { name: /^In progress \(/ }),
  ).toBeVisible();
  await expect(
    board.getByRole("heading", { name: /^Waiting \(/ }),
  ).toBeVisible();
  await expect(
    board.getByRole("heading", { name: /^Resolved & closed \(/ }),
  ).toBeVisible();
  await expect(
    board.getByRole("link", { name: /Laptop please/ }),
  ).toBeVisible();
  await expect(board.getByRole("link", { name: /New starter/ })).toBeVisible();
  await page.getByRole("button", { name: "Table" }).click();
  await expect(
    page.getByRole("button", { name: "Table", pressed: true }),
  ).toBeVisible();
});

test("narrow screens stay usable and pass axe", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 812 });
  await signIn(page);
  for (const path of ["/cases", `/cases/${CASE}`, "/admin/assets"]) {
    await page.goto(path);
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
    if (path === "/cases") {
      await page.getByRole("button", { name: "Board" }).click();
      await expect(
        page.getByRole("region", { name: "Cases by status" }),
      ).toBeVisible();
    }
    const results = await new AxeBuilder({ page })
      .withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"])
      .analyze();
    expect(
      results.violations.map(
        (v) => `${path} ${v.id}: ${v.nodes.map((n) => n.target).join(" ")}`,
      ),
    ).toEqual([]);
  }
});

const pages = [
  "/",
  "/request/starter",
  "/cases",
  `/cases/${CASE}`,
  `/cases/${RESTRICTED}`,
  "/tasks",
  "/tasks/cover",
  "/changes",
  "/notifications",
  "/knowledge",
  "/insight",
  "/documents",
  "/admin",
  "/admin/workflows",
  "/admin/catalogue",
  "/admin/sla",
  "/admin/assets",
  "/admin/macros",
  "/admin/runbooks",
  "/admin/flows",
  "/admin/schedules",
  "/admin/status",
  "/admin/federation",
  "/admin/connectors",
  "/admin/ai",
  "/admin/webhooks",
  "/audit",
];
for (const scheme of ["light", "dark"] as const) {
  test(`axe finds nothing on any page (${scheme})`, async ({ page }) => {
    test.setTimeout(120_000);
    await page.emulateMedia({ colorScheme: scheme });
    await page.goto("/signin");
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
    const audit = async (path: string) => {
      const results = await new AxeBuilder({ page })
        .withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"])
        .analyze();
      expect(
        results.violations.map(
          (v) => `${path} ${v.id}: ${v.nodes.map((n) => n.target).join(" ")}`,
        ),
      ).toEqual([]);
    };
    await page.waitForLoadState("networkidle");
    await audit("/signin");
    await signIn(page);
    for (const path of pages) {
      await page.goto(path);
      await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
      await page.waitForLoadState("networkidle");
      await audit(path);
    }
  });
}
