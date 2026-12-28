// Seeds a demonstration tenant through the API. Run once, with an admin token in ESM_TOKEN.
const base = process.env.ESM_API_URL ?? "http://localhost:1241";
const token = process.env.ESM_TOKEN;
if (!token) throw new Error("set ESM_TOKEN to an administrator's token");

async function send(path, body, method = "POST") {
  const response = await fetch(base + path, {
    method,
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!response.ok) throw new Error(`${path}: ${response.status} ${await response.text()}`);
  return response.json();
}

for (const [key, name, restricted] of [
  ["hr", "Human resources", true],
  ["finance", "Finance", true],
  ["legal", "Legal", true],
  ["it", "IT", false],
  ["facilities", "Facilities", false],
]) {
  await send("/api/departments", { key, name, restricted });
}

await send("/api/workflows", {
  key: "onboarding",
  name: "New starter onboarding",
  steps: [
    { key: "approve", title: "Approve the new starter", department: "hr", kind: "approval", due_hours: 24 },
    { key: "account", title: "Create accounts", department: "it", depends_on: ["approve"], due_hours: 24 },
    { key: "laptop", title: "Prepare a laptop", department: "it", depends_on: ["approve"], due_hours: 48 },
    { key: "desk", title: "Arrange a desk and pass", department: "facilities", depends_on: ["approve"] },
    { key: "parking", title: "Allocate parking", department: "facilities", depends_on: ["approve"],
      when: [{ field: "drives", op: "eq", value: true }] },
    { key: "welcome", title: "Welcome and induction", department: "hr", depends_on: ["account", "laptop", "desk", "parking"] },
  ],
});

const items = [
  { key: "new-starter", name: "New starter", department: "hr", workflow_key: "onboarding",
    description: "Onboard a new employee across HR, IT and facilities",
    form: [
      { key: "name", label: "Full name", kind: "text", required: true },
      { key: "start_date", label: "Start date", kind: "date", required: true },
      { key: "drives", label: "Needs parking", kind: "boolean" },
      { key: "registration", label: "Vehicle registration", kind: "text", required: true,
        when: [{ field: "drives", op: "eq", value: true }] },
    ] },
  { key: "payroll-query", name: "Payroll query", department: "hr", description: "A question about pay or payslips",
    form: [{ key: "question", label: "Your question", kind: "textarea", required: true }] },
  { key: "expense", name: "Expense claim", department: "finance", description: "Claim back money you have spent",
    form: [{ key: "amount", label: "Amount in pounds", kind: "number", required: true }],
    routing: [{ when: [{ field: "amount", op: "gt", value: 1000 }], queue: "finance-senior", priority: "high" }] },
  { key: "contract-review", name: "Contract review", department: "legal", description: "Ask legal to review a contract",
    form: [{ key: "counterparty", label: "Other party", kind: "text", required: true }] },
  { key: "hardware", name: "IT hardware", department: "it", description: "Request a laptop, screen or phone",
    form: [{ key: "item", label: "What", kind: "select", options: ["Laptop", "Screen", "Phone"], required: true }] },
  { key: "it-incident", name: "Something is broken", department: "it", kind: "incident",
    description: "Report a fault with a computer, network or application",
    form: [{ key: "what", label: "What happened", kind: "textarea", required: true }] },
  { key: "building-repair", name: "Building repair", department: "facilities", description: "Lights, heating, doors",
    form: [{ key: "place", label: "Where", kind: "text", required: true }] },
];
for (const item of items) await send("/api/catalogue", item);

for (const department of ["hr", "it", "facilities", "finance", "legal"]) {
  await send("/api/sla-policies", { department, priority: "normal", response_minutes: 240, resolve_minutes: 1440,
    calendar: { time_zone: "Europe/London", start_hour: 9, end_hour: 17 } }, "PUT");
}

await send("/api/knowledge", { department: "it", title: "Reset your password",
  body: "Open the sign-in page and choose Forgotten password." });
await send("/api/knowledge", { department: "hr", title: "Book annual leave",
  body: "Request leave in the HR system at least two weeks ahead." });
console.log("seeded");
