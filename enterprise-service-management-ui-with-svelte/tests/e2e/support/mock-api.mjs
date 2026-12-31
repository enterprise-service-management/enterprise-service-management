// A stand-in for the Rust service: fixed answers, and a record of what arrived.
import http from "node:http";
import { refusal } from "./contract.mjs";
import { identity } from "./mock-identity.mjs";

const port = Number(process.env.MOCK_PORT ?? 4194);
const auth = identity(`http://localhost:${port}`);
const id = "11111111-1111-1111-1111-111111111111";
const archived = "33333333-3333-3333-3333-333333333333";
const restricted = "22222222-2222-2222-2222-222222222222";
const users = {
  "admin-token": {
    sub: "ada",
    tenant: "acme",
    departments: ["it"],
    admin: true,
  },
  "staff-token": {
    sub: "sam",
    tenant: "acme",
    departments: ["it"],
    admin: false,
  },
};
const departments = [
  { id: "d1", key: "it", name: "Information technology", restricted: false },
  { id: "d2", key: "hr", name: "Human resources", restricted: true },
];
const catalogue = [
  {
    key: "starter",
    name: "New starter",
    department: "hr",
    department_name: "Human resources",
    description: "Onboard a colleague.",
    kind: "request",
    priority: "normal",
    active: true,
    workflow_key: null,
    routing: [],
    form: [
      {
        key: "drives",
        label: "Will they drive to work?",
        kind: "boolean",
        required: false,
        options: [],
        when: [],
      },
      {
        key: "reg",
        label: "Vehicle registration",
        kind: "text",
        required: true,
        options: [],
        when: [{ field: "drives", op: "eq", value: true }],
      },
      {
        key: "start",
        label: "Start date",
        kind: "date",
        required: true,
        options: [],
        when: [],
      },
    ],
  },
];
const task = {
  case_id: id,
  key: "approve",
  title: "Approve laptop",
  department: "it",
  kind: "approval",
  state: "ready",
  due_at: "2027-01-05T09:00:00Z",
  completed_by: null,
  note: null,
};
const laptop = {
  id: "as1",
  tag: "LT-1",
  name: "Laptop 1",
  kind: "laptop",
  retired: false,
  maintenance_mode: false,
};
const full = {
  legal_hold: false,
  id,
  number: 1,
  status: "new",
  priority: "normal",
  department: "it",
  restricted: false,
  subject: "Laptop please",
  description: "For a starter.",
  requester: "bob",
  queue: "it",
  channel: "portal",
  catalogue_name: "Laptop",
  created_at: "2027-01-04T09:00:00Z",
  form_data: { drives: false },
  tasks: [{ ...task, approver: "lead", can_decide: true }],
  links: [
    {
      from_case: id,
      to_case: restricted,
      from_number: 1,
      to_number: 2,
      relation: "caused_by",
      can_unlink: false,
    },
    {
      from_case: id,
      to_case: archived,
      from_number: 1,
      to_number: 3,
      relation: "duplicate_of",
      can_unlink: true,
    },
  ],
  assets: [laptop],
  can_work: true,
  comments: [
    {
      id: "c1",
      author: "sam",
      body: "Looking now.",
      internal: true,
      created_at: "2027-01-04T10:00:00Z",
    },
  ],
};
const tasksOnly = {
  id: restricted,
  number: 2,
  status: "in_progress",
  priority: "high",
  department: "hr",
  restricted: true,
  subject: "New starter",
  tasks: [
    { ...task, case_id: restricted, kind: "work", title: "Set up account" },
  ],
  comments: [],
  links: [],
  assets: [],
  can_work: false,
};
const closed = {
  ...full,
  id: archived,
  number: 3,
  status: "closed",
  tasks: [],
  links: [],
};
const resolvableId = "44444444-4444-4444-4444-444444444444";
const resolvable = {
  ...full,
  id: resolvableId,
  number: 4,
  kind: "incident",
  major_incident: false,
  status: "in_progress",
  tasks: [],
  links: [],
};
const gets = {
  [`/api/cases/${archived}`]: closed,
  [`/api/cases/${resolvableId}`]: resolvable,
  "/api/departments": departments,
  "/api/status-notices": {
    items: [
      {
        id: "sn1",
        title: "Planned VPN maintenance",
        body: "Brief reconnect window Sunday 02:00 UTC.",
        severity: "maintenance",
        active: true,
        created_by: "ada",
        created_at: "2027-01-04T08:00:00Z",
      },
    ],
  },
  "/api/schedules": [
    {
      id: "sc1",
      catalogue_key: "starter",
      subject: "Quarterly access review",
      description: "Audit privileged roles.",
      requester: "ada",
      interval_days: 90,
      next_run_at: "2027-04-01T09:00:00Z",
      last_run_at: null,
      active: true,
    },
  ],
  "/api/federation/peers": {
    items: [
      {
        id: "fp1",
        peer_key: "central-it",
        name: "Central Shared IT",
        remote_tenant: "central",
        default_catalogue_key: "starter",
        endpoint_url: null,
        active: true,
      },
    ],
  },
  "/api/connectors": {
    items: [
      {
        id: "cn1",
        key: "erp-finance",
        name: "Finance ERP",
        system_kind: "erp",
        endpoint_url: "https://erp.example.org/hooks/esm",
        allowed_departments: ["it"],
        active: true,
      },
    ],
  },
  "/api/changes/calendar": {
    changes: [
      {
        id,
        number: 1,
        department: "it",
        status: "in_progress",
        priority: "high",
        change_type: "normal",
        planned_start: "2027-06-11T02:00:00Z",
        planned_end: "2027-06-11T04:00:00Z",
        subject: "Database minor upgrade",
      },
    ],
    freezes: [
      {
        id: "fr1",
        name: "Year-end accounting freeze",
        starts_at: "2027-06-10T00:00:00Z",
        ends_at: "2027-06-15T23:59:59Z",
        reason: "Statutory close",
      },
    ],
  },
  [`/api/cases/${id}/federation`]: { items: [] },
  [`/api/cases/${id}/attachments`]: {
    items: [
      {
        id: "att1",
        filename: "network-log.txt",
        content_type: "text/plain",
        size_bytes: 128,
        sha256: "abc123",
        scan_status: "clean",
        uploaded_by: "sam",
        created_at: "2027-01-04T10:05:00Z",
      },
      {
        id: "att0",
        filename: "rota.csv",
        content_type: "text/csv",
        size_bytes: 64,
        sha256: "def456",
        scan_status: "unscanned",
        uploaded_by: "bob",
        created_at: "2027-01-04T10:06:00Z",
      },
    ],
  },
  [`/api/cases/${id}/ai/actions`]: {
    items: [
      {
        id: "act1",
        tool: "set_priority",
        arguments: { priority: "high" },
        rationale: "Multiple staff impacted",
        proposed_by: "sam",
        status: "pending",
        decided_by: null,
        decided_at: null,
        created_at: "2027-01-04T10:10:00Z",
      },
    ],
  },
  "/api/ai/policy": {
    enabled: false,
    provider_url: null,
    model: "",
    has_api_key: false,
    allow_restricted: false,
    allowed_tools: ["set_priority", "draft_kb"],
    max_actions_per_day: 50,
  },
  "/api/settings/semantic": { enabled: false },
  "/api/languages": { primary_language: "en", secondary_language: "cy" },
  "/api/starter-packs": [
    {
      key: "legal",
      name: "Legal, FOI & Statutory Complaints",
      description:
        "Restricted legal review, Freedom of Information (20-working-day statutory SLA) and statutory complaint tracking.",
      department: "legal",
      restricted: true,
      catalogue_keys: ["legal-foi", "legal-complaint", "legal-contract"],
      workflow_keys: ["foi-statutory"],
    },
  ],
  "/api/catalogue": catalogue,
  "/api/workflows": [
    {
      key: "on",
      name: "Onboarding",
      version: 1,
      steps: [
        {
          key: "a",
          title: "Approve",
          department: "it",
          kind: "approval",
          depends_on: [],
          when: [],
          due_hours: 8,
        },
      ],
    },
  ],
  "/api/sla-policies": [
    {
      department: "it",
      priority: "normal",
      response_minutes: 60,
      resolve_minutes: 480,
      warn_percent: 80,
      calendar: null,
    },
  ],
  "/api/sla-policies/defaults": [
    {
      priority: "normal",
      response_minutes: 120,
      resolve_minutes: 960,
      warn_percent: 80,
      calendar: null,
    },
  ],
  "/api/ola-policies": [
    {
      department: "it",
      priority: "normal",
      target_minutes: 120,
      calendar: null,
    },
  ],
  "/api/cases": [
    {
      id,
      number: 1,
      kind: "request",
      status: "new",
      priority: "normal",
      queue: "it",
      department: "it",
      assignee: null,
      created_at: "2027-01-04T09:00:00Z",
      response_due: null,
      resolve_due: null,
      subject: "Laptop please",
    },
    {
      id: restricted,
      number: 2,
      kind: "request",
      status: "in_progress",
      priority: "high",
      queue: "hr",
      department: "hr",
      assignee: null,
      created_at: "2027-01-04T09:00:00Z",
      response_due: null,
      resolve_due: null,
      subject: "New starter",
    },
  ],
  "/api/webhooks": [
    { id: "w1", url: "https://erp.example.org/in", events: ["case.created"] },
  ],
  "/api/assets": [laptop],
  [`/api/assets/${laptop.id}/cases`]: [
    {
      id,
      number: 1,
      kind: "request",
      status: "new",
      priority: "normal",
      queue: "it",
      department: "it",
      assignee: null,
      created_at: "2027-01-04T09:00:00Z",
      response_due: null,
      resolve_due: null,
      subject: "Laptop please",
    },
  ],
  "/api/users": [
    { user_name: "ada", display_name: "Ada Lovelace" },
    { user_name: "sam", display_name: "Sam Taylor" },
  ],
  "/api/macros": [
    {
      id: "m1",
      department: "it",
      name: "Password reset complete",
      body: "Your password has been reset. Please sign in again.",
      target_status: "resolved",
      internal: false,
      created_at: "2027-01-04T10:00:00Z",
    },
  ],
  "/api/runbooks": {
    items: [
      {
        id: "rb1",
        key: "db-failover",
        title: "Database failover checklist",
        description: "Controlled primary failover steps.",
        department: "it",
        steps: [
          {
            key: "snapshot",
            title: "Take WAL snapshot",
            department: "it",
            kind: "work",
            depends_on: [],
            when: [],
            due_hours: 2,
          },
        ],
      },
    ],
  },
  [`/api/cases/${id}`]: full,
  [`/api/cases/${id}/access`]: {
    department: "it",
    restricted: false,
    requester: "bob",
    administrators_see: true,
    task_departments: [],
    active_approval_cover: [
      {
        department: "it",
        approver: "lead",
        deputy: "ada",
        ends_at: "2027-01-06T17:00:00Z",
      },
    ],
  },
  [`/api/cases/${restricted}`]: tasksOnly,
  "/api/tasks": [{ ...task, case_number: 1, approver: "lead" }],
  "/api/knowledge": [
    {
      id: "a1",
      title: "Reset your password",
      body: "Use the portal.",
      department_id: "d1",
      published: true,
    },
  ],
  "/api/flows": {
    items: [
      {
        id: "f1",
        key: "vpn-check",
        title: "VPN troubleshooter",
        description: "Check common VPN issues first.",
        department: "it",
        department_name: "Information technology",
        fallback_catalogue_key: "starter",
        start_node: "start",
        published: true,
        nodes: [
          {
            id: "start",
            prompt: "Can you open external websites?",
            options: [
              { label: "Yes", next: "escalate" },
              { label: "No", next: "wifi" },
            ],
          },
          {
            id: "wifi",
            prompt: "Reconnect to Wi-Fi",
            resolution: "Reconnect to your local Wi-Fi network first.",
          },
          {
            id: "escalate",
            prompt: "Still unable to connect after approving MFA?",
            catalogue_key: "starter",
          },
        ],
      },
    ],
  },
  "/api/analytics/summary": {
    departments: [
      {
        department: "it",
        total: 3,
        open: 1,
        breached: 0,
        with_targets: 3,
        median_resolve_seconds: 3600,
        p90_resolve_seconds: 90000,
        satisfaction_responses: 5,
        satisfaction_average: 4.2,
      },
    ],
    assistant: { asked: 2, helped: 1, not_helped: 1 },
  },
  "/api/analytics/process": [
    { from: "new", to: "in_progress", count: 2, median_seconds: 600 },
  ],
  "/api/analytics/trends": {
    days: 30,
    bucket: "week",
    series: [{ period: "2027-01-04", opened: 5, resolved: 3, breached: 1 }],
    handoffs: [{ department: "it", tasks_completed: 2, median_seconds: 1800 }],
  },
  "/api/analytics/language-parity": {
    languages: [
      {
        language: "en",
        suppressed: false,
        total: 10,
        breached: 1,
        median_response_seconds: 600,
        median_resolve_seconds: 3600,
      },
      {
        language: "cy",
        suppressed: true,
        total: null,
        breached: null,
        median_response_seconds: null,
        median_resolve_seconds: null,
      },
    ],
  },
  "/api/audit": [
    {
      seq: 1,
      at_micros: 1798000000000000,
      actor: "ada",
      action: "department.created",
      subject: "d1",
      detail: { key: "it" },
    },
  ],
  "/api/audit/verify": { intact: true, entries: 1 },
  "/api/audit/anchor": {
    tenant: "acme",
    entries: 1,
    last_seq: 1,
    tail_hash: "a1b2c3d4e5f60718293a4b5c6d7e8f90",
    last_at_micros: 1798761600000000,
    anchored_at: "2027-01-01T00:00:00Z",
  },
  "/api/assets/as1/dependencies": {
    depends_on: [],
    depended_on_by: [],
  },
};

const adminExtras = [
  { ...catalogue[0], key: "old", name: "Old item", active: false },
  {
    ...catalogue[0],
    key: "unused-it",
    name: "Unused IT item",
    department: "it",
    department_name: "Information technology",
    active: false,
  },
];
let seen = [];
const covers = new Map();
const readBy = new Set();
const acceptedRequests = new Set();
/** The address headers of each authenticated request. */
const addresses = [];
/** Writes the stand-in accepts and has nothing to remember about. */
const acknowledged = [
  /^POST \/api\/assist\/[^/]+\/feedback$/,
  /^POST \/api\/assets$/,
  /^POST \/api\/catalogue$/,
  /^POST \/api\/cases\/[^/]+\/(comments|links|assets|erase)$/,
  /^DELETE \/api\/webhooks\/[^/]+$/,
];
/** Writes the service would not have taken, or that nothing here answers. */
const refused = [];

http
  .createServer((req, res) => {
    const chunks = [];
    req.on("data", (c) => chunks.push(c));
    req.on("end", () => {
      const url = new URL(req.url, "http://mock");
      const send = (status, value) => {
        res.writeHead(status, { "content-type": "application/json" });
        res.end(JSON.stringify(value));
      };
      if (url.pathname === "/__health") return send(200, {});
      if (url.pathname === "/__seen") return send(200, seen);
      if (url.pathname === "/__addresses") return send(200, addresses);
      // Read and forget.
      if (url.pathname === "/__refused") return send(200, refused.splice(0));
      const sent = Buffer.concat(chunks).toString();
      if (auth.handle(req, res, url, sent, send)) return;
      const token = (req.headers.authorization ?? "").replace("Bearer ", "");
      const me = users[token];
      if (!me) return send(401, { status: 401, detail: "bad token" });
      addresses.push({
        method: req.method,
        path: url.pathname,
        forwardedFor: req.headers["x-forwarded-for"] ?? null,
        realIp: req.headers["x-real-ip"] ?? null,
      });
      const text = Buffer.concat(chunks).toString();
      const body = text ? JSON.parse(text) : null;
      const refuse = ({ status, detail }) => {
        refused.push(detail);
        return send(status, { status, detail });
      };
      if (req.method !== "GET") {
        seen.push({ method: req.method, path: url.pathname, body });
        const wrong = refusal(req.method, url.pathname, body);
        if (wrong) return refuse(wrong);
      }
      if (
        req.method === "DELETE" &&
        url.pathname === `/api/cases/${id}/assets/${laptop.id}`
      ) {
        full.assets = [];
        return send(200, {});
      }
      if (
        req.method === "DELETE" &&
        url.pathname === `/api/cases/${id}/links/${archived}/duplicate_of`
      ) {
        full.links = full.links.filter((link) => link.to_case !== archived);
        return send(200, {});
      }
      if (url.pathname === "/api/retention" && req.method === "PUT") {
        departments.find((d) => d.key === body.department).retention_days =
          body.retention_days;
        return send(200, {});
      }
      if (
        url.pathname === `/api/cases/${archived}/legal-hold` &&
        req.method === "PUT"
      ) {
        closed.legal_hold = body.legal_hold;
        return send(200, {});
      }
      if (url.pathname === "/api/approval-cover") {
        if (req.method === "GET") return send(200, covers.get(me.sub) ?? []);
        if (req.method === "PUT") {
          covers.set(me.sub, [
            { id: "c1", starts_at: new Date().toISOString(), ...body },
          ]);
          return send(200, { id: "c1" });
        }
      }
      if (
        url.pathname === "/api/approval-cover/c1/revoke" &&
        req.method === "POST"
      ) {
        covers.delete(me.sub);
        return send(200, {});
      }
      if (url.pathname === "/api/me")
        return send(200, {
          ...me,
          unread_notifications: readBy.has(me.sub) ? 0 : 1,
        });
      if (
        url.pathname === "/api/notifications/n1/read" &&
        req.method === "POST"
      ) {
        readBy.add(me.sub);
        return send(200, {});
      }
      if (url.pathname === "/api/notifications" && req.method === "GET") {
        return send(200, [
          {
            id: "n1",
            case_id: id,
            case_number: 1,
            kind: "case.commented",
            state: null,
            created_at: "2027-01-04T09:00:00Z",
            read: readBy.has(me.sub),
          },
        ]);
      }
      if (req.method === "GET") {
        if (url.pathname.startsWith("/api/compliance/dsar/")) {
          const subject = decodeURIComponent(
            url.pathname.slice("/api/compliance/dsar/".length),
          );
          return send(200, {
            subject,
            exported_at: "2027-01-01T00:00:00Z",
            profile: { user_name: subject },
            cases: [{ number: 1, subject: "Laptop please" }],
            restricted_departments_omitted: ["hr", "legal"],
            audit_events_count: 3,
          });
        }
        if (url.pathname === "/api/analytics/export") {
          const json = url.searchParams.get("format") === "json";
          res.writeHead(200, {
            "content-type": json ? "application/json" : "text/csv",
          });
          return res.end(json ? '{"departments":[]}' : "department,total\n");
        }
        // The administrators' list, which includes what has been withdrawn.
        if (url.pathname === "/api/assets") {
          const kind = url.searchParams.get("kind")?.toLowerCase() ?? "";
          const site = url.searchParams.get("site")?.toLowerCase() ?? "";
          const maintenance = url.searchParams.get("maintenance");
          const rows = gets["/api/assets"].filter((a) => {
            if (kind && a.kind.toLowerCase() !== kind) return false;
            if (site && (a.site ?? "").toLowerCase() !== site) return false;
            if (maintenance === "true" && !a.maintenance_mode) return false;
            if (maintenance === "false" && a.maintenance_mode) return false;
            return true;
          });
          return send(200, rows);
        }
        if (
          url.pathname === "/api/catalogue" &&
          url.searchParams.get("all") === "true"
        )
          return send(200, [...catalogue, ...adminExtras]);
        // A queue long enough for two pages.
        if (url.searchParams.get("queue") === "busy") {
          const all = Array.from({ length: 60 }, (_, i) => ({
            ...gets["/api/cases"][0],
            id: `busy-${i + 1}`,
            number: i + 1,
            subject: `Busy case ${i + 1}`,
          }));
          const from = Number(url.searchParams.get("offset") ?? 0);
          const limit = Number(url.searchParams.get("limit") ?? 200);
          return send(200, all.slice(from, from + limit));
        }
        return url.pathname in gets
          ? send(200, gets[url.pathname])
          : send(404, { detail: "not found" });
      }
      if (req.method === "POST" && url.pathname.endsWith("/presence")) {
        return send(200, { others: [] });
      }
      if (
        req.method === "POST" &&
        url.pathname === "/api/channels/chat/handoff"
      ) {
        return send(200, { id, number: 1 });
      }
      if (req.method === "POST" && url.pathname === "/api/cases/triage") {
        return send(200, {
          suggested_catalogue: {
            key: "starter",
            name: "New starter",
            department: "hr",
            kind: "request",
            priority: "normal",
          },
          suggested_articles: [
            { id: "a1", title: "Reset your password", department: "it" },
          ],
          similar_cases: [
            {
              id: archived,
              number: 3,
              kind: "request",
              status: "closed",
              priority: "normal",
              department: "it",
              subject: "Prior laptop provisioning",
              resolved_at: "2027-01-03T12:00:00Z",
              latest_public_note: "Issued standard laptop from stock.",
            },
          ],
          semantic_enabled: true,
          semantic_duplicates: [
            {
              id: resolvableId,
              number: 4,
              kind: "incident",
              status: "in_progress",
              priority: "normal",
              department: "it",
              subject: "Laptop for a new starter",
              similarity: 0.61,
            },
          ],
        });
      }
      if (req.method === "PUT" && url.pathname.endsWith("/workaround")) {
        return send(200, {
          known_error: Boolean(body?.known_error),
          workaround: body?.workaround ?? null,
        });
      }
      if (
        req.method === "POST" &&
        url.pathname.includes("/runbooks/") &&
        url.pathname.endsWith("/apply")
      ) {
        const key = url.pathname.split("/")[5];
        return send(200, { runbook: key, steps_added: 1 });
      }
      if (req.method === "POST" && url.pathname.endsWith("/draft-article")) {
        return send(200, {
          id: "kb-draft-1",
          title: "Laptop please",
          department: "it",
          published: false,
        });
      }
      if (req.method === "POST" && url.pathname.endsWith("/pir")) {
        return send(200, {
          major_incident_id: id,
          pir_case_id: archived,
          pir_case_number: 3,
          runbook_key: body?.runbook_key ?? null,
          steps_added: body?.runbook_key ? 1 : 0,
        });
      }
      if (req.method === "PUT" && url.pathname.endsWith("/schedule")) {
        return send(200, {
          change_type: body?.change_type ?? "normal",
          planned_start: body?.planned_start,
          planned_end: body?.planned_end,
          conflicts: {
            freezes: [],
            asset_overlaps: [
              {
                case_id: archived,
                case_number: 3,
                asset_tag: "LT-1",
                planned_start: body?.planned_start,
                planned_end: body?.planned_end,
                subject: "Patch LT-1",
              },
            ],
            hidden_asset_overlaps: 2,
          },
        });
      }
      if (req.method === "POST" && url.pathname.endsWith("/subcases")) {
        return send(200, { id: archived, number: 99 });
      }
      if (req.method === "PUT" && url.pathname.endsWith("/hazard")) {
        const score = body.likelihood * body.severity;
        const band =
          score <= 4
            ? "low"
            : score <= 9
              ? "moderate"
              : score <= 15
                ? "high"
                : "critical";
        if (url.pathname.includes(resolvableId)) {
          resolvable.hazard_likelihood = body.likelihood;
          resolvable.hazard_severity = body.severity;
          resolvable.hazard_summary = body.summary ?? null;
        }
        return send(200, {
          likelihood: body.likelihood,
          severity: body.severity,
          score,
          band,
        });
      }
      if (req.method === "POST" && url.pathname.endsWith("/broadcast")) {
        return send(200, {
          children_updated: 1,
          children_resolved: body?.resolve_children ? 1 : 0,
        });
      }
      if (req.method === "PATCH" && url.pathname.startsWith("/api/cases/")) {
        const caseId = url.pathname.slice("/api/cases/".length);
        const item = gets["/api/cases"].find((c) => c.id === caseId);
        if (item && body) {
          if ("assignee" in body) item.assignee = body.assignee || null;
          if ("priority" in body) item.priority = body.priority;
          if ("status" in body) item.status = body.status;
          if ("major_incident" in body)
            item.major_incident = body.major_incident;
        }
        if (caseId === resolvableId && body && "major_incident" in body) {
          resolvable.major_incident = body.major_incident;
        }
        return send(200, {});
      }
      if (
        req.method === "POST" &&
        url.pathname.startsWith("/api/starter-packs/") &&
        url.pathname.endsWith("/apply")
      ) {
        const key = url.pathname.split("/")[3];
        return send(200, {
          key,
          departments_created: 1,
          workflows_created: 1,
          catalogue_created: 3,
        });
      }
      if (req.method === "POST" && url.pathname === "/api/macros") {
        const created = {
          id: `m${gets["/api/macros"].length + 1}`,
          ...body,
          created_at: "2027-01-04T10:00:00Z",
        };
        gets["/api/macros"].push(created);
        return send(200, { id: created.id });
      }
      if (req.method === "PUT" && url.pathname.startsWith("/api/macros/")) {
        const macroId = url.pathname.slice("/api/macros/".length);
        const macro = gets["/api/macros"].find((m) => m.id === macroId);
        if (!macro) return send(404, { detail: "not found" });
        Object.assign(macro, body);
        return send(200, {});
      }
      if (req.method === "DELETE" && url.pathname.startsWith("/api/macros/")) {
        const macroId = url.pathname.slice("/api/macros/".length);
        gets["/api/macros"] = gets["/api/macros"].filter(
          (m) => m.id !== macroId,
        );
        return send(200, {});
      }
      if (req.method === "PUT" && url.pathname === `/api/assets/${laptop.id}`) {
        Object.assign(laptop, body);
        return send(200, {});
      }
      if (
        req.method === "DELETE" &&
        url.pathname.startsWith("/api/catalogue/")
      ) {
        const key = url.pathname.slice("/api/catalogue/".length);
        const index = adminExtras.findIndex((item) => item.key === key);
        if (index !== -1) adminExtras.splice(index, 1);
        return send(200, {});
      }
      if (
        req.method === "POST" &&
        url.pathname.startsWith("/api/knowledge/") &&
        url.pathname.endsWith("/feedback")
      ) {
        const articleId = url.pathname.split("/")[3];
        const article = gets["/api/knowledge"].find((a) => a.id === articleId);
        if (!article) return send(404, { detail: "not found" });
        if (body.helpful) article.helpful_yes = (article.helpful_yes ?? 0) + 1;
        else article.helpful_no = (article.helpful_no ?? 0) + 1;
        return send(200, {
          helpful_yes: article.helpful_yes ?? 0,
          helpful_no: article.helpful_no ?? 0,
        });
      }
      if (req.method === "PUT" && url.pathname.startsWith("/api/knowledge/")) {
        const articleId = url.pathname.slice("/api/knowledge/".length);
        const article = gets["/api/knowledge"].find((a) => a.id === articleId);
        if (!article) return send(404, { detail: "not found" });
        const dept = departments.find((d) => d.key === body.department);
        Object.assign(article, {
          title: body.title,
          body: body.body,
          department_id: dept?.id ?? article.department_id,
          published: body.published ?? article.published,
        });
        // The service's contract: an absent field is kept, null or "" clears it.
        for (const key of [
          "review_due_at",
          "secondary_title",
          "secondary_body",
        ]) {
          if (key in body) article[key] = body[key] || null;
        }
        return send(200, {});
      }
      if (
        req.method === "PUT" &&
        url.pathname === "/api/sla-policies/defaults"
      ) {
        const list = gets["/api/sla-policies/defaults"];
        const idx = list.findIndex((p) => p.priority === body.priority);
        if (idx >= 0) list[idx] = body;
        else list.push(body);
        return send(200, {});
      }
      if (req.method === "POST" && url.pathname === "/api/status-notices") {
        const added = {
          id: `sn-${gets["/api/status-notices"].items.length + 1}`,
          title: body.title,
          body: body.body,
          severity: body.severity,
          active: true,
          created_by: me.sub,
          created_at: "2027-01-04T09:00:00Z",
        };
        gets["/api/status-notices"].items.push(added);
        return send(201, { id: added.id });
      }
      if (
        req.method === "DELETE" &&
        url.pathname.startsWith("/api/status-notices/")
      ) {
        const nid = url.pathname.slice("/api/status-notices/".length);
        gets["/api/status-notices"].items = gets[
          "/api/status-notices"
        ].items.filter((n) => n.id !== nid);
        return send(204, {});
      }
      if (req.method === "POST" && url.pathname === "/api/runbooks") {
        const added = {
          id: `rb-${gets["/api/runbooks"].items.length + 1}`,
          key: body.key,
          title: body.title,
          description: body.description ?? "",
          department: body.department,
          steps: body.steps ?? [],
        };
        gets["/api/runbooks"].items.push(added);
        return send(200, { id: added.id });
      }
      if (
        req.method === "DELETE" &&
        url.pathname.startsWith("/api/runbooks/")
      ) {
        const rid = url.pathname.slice("/api/runbooks/".length);
        gets["/api/runbooks"].items = gets["/api/runbooks"].items.filter(
          (r) => r.id !== rid,
        );
        return send(204, {});
      }
      if (req.method === "POST" && url.pathname === "/api/connectors") {
        const added = {
          id: `cn-${gets["/api/connectors"].items.length + 1}`,
          key: body.key,
          name: body.name,
          system_kind: body.system_kind,
          endpoint_url: body.endpoint_url,
          allowed_departments: body.allowed_departments ?? [],
          active: true,
        };
        gets["/api/connectors"].items.push(added);
        return send(201, {
          ...added,
          secret: body.secret ?? "generated-connector-secret-5678",
        });
      }
      if (
        req.method === "DELETE" &&
        url.pathname.startsWith("/api/connectors/")
      ) {
        const cid = url.pathname.slice("/api/connectors/".length);
        gets["/api/connectors"].items = gets["/api/connectors"].items.filter(
          (c) => c.id !== cid,
        );
        return send(204, {});
      }
      if (req.method === "POST" && url.pathname === "/api/change-freezes") {
        const added = {
          id: `fr-${gets["/api/changes/calendar"].freezes.length + 1}`,
          name: body.name,
          starts_at: body.starts_at,
          ends_at: body.ends_at,
          reason: body.reason ?? "",
        };
        gets["/api/changes/calendar"].freezes.push(added);
        return send(201, { id: added.id });
      }
      if (
        req.method === "DELETE" &&
        url.pathname.startsWith("/api/change-freezes/")
      ) {
        const fid = url.pathname.slice("/api/change-freezes/".length);
        gets["/api/changes/calendar"].freezes = gets[
          "/api/changes/calendar"
        ].freezes.filter((f) => f.id !== fid);
        return send(204, {});
      }
      if (req.method === "POST" && url.pathname === "/api/federation/peers") {
        const added = {
          id: `fp-${gets["/api/federation/peers"].items.length + 1}`,
          peer_key: body.peer_key,
          name: body.name,
          remote_tenant: body.remote_tenant,
          default_catalogue_key: body.default_catalogue_key,
          endpoint_url: body.endpoint_url ?? null,
          active: true,
        };
        gets["/api/federation/peers"].items.push(added);
        return send(201, {
          ...added,
          secret: body.secret ?? "generated-federation-secret-1234",
        });
      }
      if (
        req.method === "DELETE" &&
        url.pathname.startsWith("/api/federation/peers/")
      ) {
        const pid = url.pathname.slice("/api/federation/peers/".length);
        gets["/api/federation/peers"].items = gets[
          "/api/federation/peers"
        ].items.filter((p) => p.id !== pid);
        return send(204, {});
      }
      if (
        req.method === "POST" &&
        url.pathname === `/api/cases/${id}/federate`
      ) {
        gets[`/api/cases/${id}/federation`].items.push({
          id: "fl-1",
          peer_key: body.peer_key,
          peer_name: "Central Shared IT",
          direction: "outbound",
          mode: body.mode,
          remote_tenant: "central",
          remote_case_id: id,
          remote_case_number: null,
          remote_status: "new",
          last_synced_at: "2027-01-01T00:00:00Z",
        });
        return send(201, { peer_key: body.peer_key, mode: body.mode });
      }
      if (req.method === "POST" && url.pathname === "/api/schedules") {
        // As the service does, check the answers against the item's form.
        if (body.catalogue_key === "starter" && !body.form?.start)
          return send(422, { status: 422, detail: "start: is required" });
        const added = {
          id: `sc-${gets["/api/schedules"].length + 1}`,
          ...body,
          last_run_at: null,
          active: true,
        };
        gets["/api/schedules"].push(added);
        return send(200, { id: added.id });
      }
      if (req.method === "POST" && url.pathname === "/api/schedules/run") {
        return send(200, { triggered: 1, failed: 0 });
      }
      if (
        req.method === "DELETE" &&
        url.pathname.startsWith("/api/schedules/")
      ) {
        const sid = url.pathname.slice("/api/schedules/".length);
        gets["/api/schedules"] = gets["/api/schedules"].filter(
          (s) => s.id !== sid,
        );
        return send(200, {});
      }
      if (req.method === "PUT" && url.pathname.startsWith("/api/webhooks/")) {
        const id = url.pathname.slice("/api/webhooks/".length);
        const hook = gets["/api/webhooks"].find((w) => w.id === id);
        if (!hook) return send(404, { detail: "not found" });
        Object.assign(hook, body);
        return send(200, {});
      }
      if (url.pathname === "/api/webhooks")
        return send(200, { id: "w2", secret: "whsec_dGVzdA==" });
      if (url.pathname === "/api/requests") {
        if (body.subject === "Rate limited") {
          res.setHeader("Retry-After", "15");
          return send(429, { detail: "Try again in 15 seconds." });
        }
        const key = req.headers["idempotency-key"];
        if (key && body.form.start) {
          if (acceptedRequests.has(key))
            res.setHeader("Idempotent-Replayed", "true");
          acceptedRequests.add(key);
        }
        return body.form.start
          ? send(200, { id, number: 1 })
          : send(422, {
              status: 422,
              detail: "start: is required",
              code: "invalid",
            });
      }
      if (url.pathname === "/api/assist") {
        return send(200, {
          id: "q1",
          articles: [
            {
              id: "a1",
              title: "Reset your password",
              body: "Use the portal.",
              score: 0.9,
            },
          ],
          catalogue: [],
        });
      }
      if (url.pathname === `/api/cases/${id}/attachments`) {
        const list = gets[`/api/cases/${id}/attachments`].items;
        const created = {
          id: `att-${list.length + 1}`,
          filename: body.filename,
          content_type: body.content_type,
          size_bytes: 16,
          sha256: "deadbeef",
          scan_status: "clean",
          uploaded_by: "ada",
          created_at: "2027-01-04T11:00:00Z",
        };
        list.push(created);
        return send(201, created);
      }
      if (
        req.method === "DELETE" &&
        url.pathname.startsWith("/api/attachments/")
      ) {
        const attId = url.pathname.slice("/api/attachments/".length);
        gets[`/api/cases/${id}/attachments`].items = gets[
          `/api/cases/${id}/attachments`
        ].items.filter((a) => a.id !== attId);
        return send(204, "");
      }
      if (url.pathname.endsWith("/ai/assist")) {
        // As the service does when the model says nothing.
        if (body.mode === "triage")
          return send(422, { detail: "The model returned no text." });
        return send(200, {
          mode: body.mode,
          model: "sovereign-llm-v1",
          output: "AI Summary: Employee requires replacement laptop.",
          truncated: body.mode === "draft_kb",
        });
      }
      if (url.pathname === `/api/cases/${id}/ai/actions`) {
        const list = gets[`/api/cases/${id}/ai/actions`].items;
        const created = {
          id: `act-${list.length + 1}`,
          tool: body.tool,
          arguments: body.arguments ?? {},
          rationale: body.rationale ?? "",
          proposed_by: "ada",
          status: "pending",
          decided_by: null,
          decided_at: null,
          created_at: "2027-01-04T11:05:00Z",
        };
        list.unshift(created);
        return send(201, created);
      }
      if (
        url.pathname.endsWith("/decide") &&
        url.pathname.includes("/ai/actions/")
      ) {
        const parts = url.pathname.split("/");
        const actionId = parts[parts.length - 2];
        const target = gets[`/api/cases/${id}/ai/actions`].items.find(
          (a) => a.id === actionId,
        );
        if (target) {
          target.status = body.decision === "approve" ? "approved" : "rejected";
          target.decided_by = "ada";
        }
        return send(200, {
          id: actionId,
          status: target?.status ?? "approved",
        });
      }
      if (req.method === "PUT" && url.pathname === "/api/ai/policy") {
        gets["/api/ai/policy"] = {
          enabled: Boolean(body.enabled),
          provider_url: body.provider_url ?? null,
          model: body.model ?? "",
          has_api_key:
            Boolean(body.api_key) || gets["/api/ai/policy"].has_api_key,
          allow_restricted: Boolean(body.allow_restricted),
          allowed_tools: body.allowed_tools ?? [],
          max_actions_per_day: Number(body.max_actions_per_day ?? 50),
        };
        return send(200, gets["/api/ai/policy"]);
      }
      if (req.method === "PUT" && url.pathname === "/api/settings/semantic") {
        gets["/api/settings/semantic"] = { enabled: Boolean(body.enabled) };
        return send(200, gets["/api/settings/semantic"]);
      }
      if (url.pathname === "/api/flows") {
        const list = gets["/api/flows"].items;
        const created = {
          id: `flow-${list.length + 1}`,
          key: body.key,
          title: body.title,
          description: body.description ?? "",
          department: body.department,
          department_name:
            gets["/api/departments"].find((d) => d.key === body.department)
              ?.name ?? body.department,
          fallback_catalogue_key: body.fallback_catalogue_key ?? null,
          start_node: body.start_node,
          nodes: body.nodes ?? [],
          published: Boolean(body.published),
        };
        const idx = list.findIndex((f) => f.key === body.key);
        if (idx >= 0) list[idx] = created;
        else list.push(created);
        return send(201, { id: created.id, key: created.key });
      }
      if (req.method === "DELETE" && url.pathname.startsWith("/api/flows/")) {
        const id = url.pathname.slice("/api/flows/".length);
        gets["/api/flows"].items = gets["/api/flows"].items.filter(
          (f) => f.id !== id,
        );
        return send(204, "");
      }
      if (url.pathname === "/api/workflows")
        return send(200, { key: body.key, version: 2 });
      if (url.pathname === "/api/documents/extract") {
        return send(200, {
          fields: [{ field: "invoice_number", value: "INV-1", line: 1 }],
        });
      }
      if (url.pathname === "/api/documents/extract/upload") {
        return send(200, {
          source: "pdf",
          extracted_chars: 48,
          fields: [{ field: "invoice_number", value: "INV-UPLOAD-9", line: 1 }],
        });
      }
      const write = `${req.method} ${url.pathname}`;
      if (acknowledged.some((known) => known.test(write))) return send(200, {});
      // Never a quiet success: an unanswered write is a hole in the tests.
      return refuse({
        status: 501,
        detail: `mock: no handler for ${req.method} ${url.pathname}`,
      });
    });
  })
  .listen(port);
