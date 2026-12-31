// Shapes of the service's JSON (service src/routes/*.rs).

import type { Condition } from "../rules.js";

export interface Me {
  sub: string;
  tenant: string;
  departments: string[];
  admin: boolean;
  unread_notifications?: number;
}

export interface InboxEntry {
  id: string;
  case_id: string;
  case_number: number;
  kind: string;
  state: string | null;
  created_at: string;
  read: boolean;
}

export interface Department {
  retention_days?: number;
  id: string;
  key: string;
  name: string;
  restricted: boolean;
}

export type FieldKind =
  "text" | "textarea" | "number" | "date" | "boolean" | "select" | "email";

export interface Field {
  key: string;
  label: string;
  kind: FieldKind;
  required?: boolean;
  options?: string[];
  when?: Condition[];
}

export type Priority = "low" | "normal" | "high" | "urgent";

export type Status =
  | "new"
  | "in_progress"
  | "waiting"
  | "resolved"
  | "closed"
  | "rejected"
  | "cancelled";

export interface RoutingRule {
  when?: Condition[];
  queue?: string | null;
  priority?: Priority | null;
}

export interface CatalogueItem {
  key: string;
  name: string;
  department: string;
  department_name: string;
  description: string;
  secondary_name?: string | null;
  secondary_description?: string | null;
  translation_stale?: boolean;
  kind: string;
  form: Field[];
  routing: RoutingRule[];
  workflow_key: string | null;
  priority: Priority;
  active: boolean;
}

export interface Step {
  key: string;
  title: string;
  department: string;
  kind: "work" | "approval";
  approver?: string | null;
  approvers?: string[];
  quorum?: number | null;
  depends_on: string[];
  when: Condition[];
  due_hours: number | null;
}

export interface Workflow {
  key: string;
  name: string;
  version: number;
  steps: Step[];
}

export interface Calendar {
  holidays?: string[];
  time_zone: string;
  start_hour: number;
  end_hour: number;
}

export interface SlaPolicy {
  department: string;
  priority: Priority;
  response_minutes: number;
  resolve_minutes: number;
  warn_percent: number;
  calendar: Calendar | null;
}

export interface DefaultSlaPolicy {
  priority: Priority;
  response_minutes: number;
  resolve_minutes: number;
  warn_percent: number;
  calendar: Calendar | null;
}

export interface OlaPolicy {
  department: string;
  priority: Priority;
  target_minutes: number;
  calendar: Calendar | null;
}

export interface CaseHeading {
  id: string;
  number: number;
  kind: string;
  status: Status;
  priority: Priority;
  queue: string;
  department: string;
  assignee: string | null;
  major_incident?: boolean;
  created_at: string;
  response_due: string | null;
  resolve_due: string | null;
  subject: string;
}

export interface ApprovalCover {
  id: string;
  department: string;
  deputy: string;
  starts_at: string;
  ends_at: string;
}

export interface Task {
  approver?: string | null;
  approvers?: string[];
  quorum?: number;
  approvals_count?: number;
  voters?: string[];
  can_decide?: boolean;
  case_id: string;
  case_number?: number;
  key: string;
  title: string;
  department: string;
  kind: "work" | "approval";
  state: "pending" | "ready" | "done" | "rejected" | "skipped";
  due_at: string | null;
  paused?: boolean;
  completed_by: string | null;
  note: string | null;
}

export interface Comment {
  id: string;
  author: string;
  body: string;
  internal: boolean;
  created_at: string;
}

/** Many fields are absent when only a restricted case's tasks may be seen. */
export type Relation =
  "relates_to" | "caused_by" | "duplicate_of" | "resolved_by";

export interface Asset {
  id: string;
  tag: string;
  name: string;
  kind: string;
  owner?: string | null;
  retired?: boolean;
  maintenance_mode?: boolean;
  site?: string | null;
  building?: string | null;
  maintenance_window?: string | null;
  access_clearance?: string | null;
}

export interface DirectoryUser {
  user_name: string;
  display_name: string;
}

export interface AgentMacro {
  id: string;
  department: string;
  name: string;
  body: string;
  target_status: "in_progress" | "waiting" | "resolved" | null;
  internal: boolean;
  created_at: string;
}

export interface StarterPackSummary {
  key: string;
  name: string;
  description: string;
  department: string;
  restricted: boolean;
  catalogue_keys: string[];
  workflow_keys: string[];
}

export interface Webhook {
  id: string;
  url: string;
  events: string[];
}

export interface CaseAccess {
  department: string;
  restricted: boolean;
  requester: string;
  administrators_see: boolean;
  task_departments: { department: string; scope: "tasks_only" | "read_only" }[];
  active_approval_cover: {
    department: string;
    approver: string;
    deputy: string;
    ends_at: string;
  }[];
}

export interface CaseDetail {
  legal_hold?: boolean;
  id: string;
  number: number;
  status: Status;
  priority: Priority;
  department: string;
  restricted: boolean;
  subject: string;
  kind?: string;
  major_incident?: boolean;
  hazard_likelihood?: number | null;
  hazard_severity?: number | null;
  hazard_summary?: string | null;
  known_error?: boolean;
  workaround?: string | null;
  linked_known_errors?: {
    case_id: string;
    case_number: number;
    subject: string;
    workaround: string;
  }[];
  change_type?: "standard" | "normal" | "emergency" | null;
  planned_start?: string | null;
  planned_end?: string | null;
  description?: string;
  form_data?: Record<string, unknown>;
  requester?: string;
  assignee?: string | null;
  queue?: string;
  channel?: string;
  catalogue_name?: string;
  created_at?: string;
  response_due?: string | null;
  resolve_due?: string | null;
  tasks: Task[];
  comments: Comment[];
  links: {
    from_case: string;
    to_case: string;
    from_number: number;
    to_number: number;
    can_unlink: boolean;
    relation: Relation;
  }[];
  assets: Asset[];
  can_work: boolean;
  can_email?: boolean;
  satisfaction_rated?: boolean;
}

export interface Article {
  id: string;
  title: string;
  body: string;
  department_id: string | null;
  published?: boolean;
  review_due_at?: string | null;
  helpful_yes?: number;
  helpful_no?: number;
  secondary_title?: string | null;
  secondary_body?: string | null;
  translation_stale?: boolean;
}

export interface TenantLanguages {
  primary_language: string;
  secondary_language: string | null;
}

export interface LanguageParityReport {
  languages: {
    language: string;
    suppressed: boolean;
    total: number | null;
    breached: number | null;
    median_response_seconds: number | null;
    median_resolve_seconds: number | null;
  }[];
}

export interface Assistance {
  id: string;
  articles: { id: string; title: string; body: string; score: number }[];
  catalogue: {
    key: string;
    name: string;
    description: string;
    score: number;
  }[];
}

export interface Summary {
  departments: {
    department: string;
    total: number;
    open: number;
    breached: number;
    with_targets: number;
    median_resolve_seconds: number | null;
    p90_resolve_seconds: number | null;
    satisfaction_responses?: number | null;
    satisfaction_average?: number | null;
  }[];
  assistant: { asked: number; helped: number; not_helped: number };
}

export interface ProcessEdge {
  from: string;
  to: string;
  count: number;
  median_seconds: number;
}

export interface AnalyticsTrends {
  days: number;
  bucket: "day" | "week";
  series: {
    period: string;
    opened: number;
    resolved: number;
    breached: number;
  }[];
  handoffs: {
    department: string;
    tasks_completed: number;
    median_seconds: number | null;
  }[];
}

export interface AuditEntry {
  seq: number;
  at_micros: number;
  actor: string;
  action: string;
  subject: string;
  detail: unknown;
}

export type Verification =
  { intact: true; entries: number } | { intact: false; first_bad_seq: number };

export interface Found {
  field: string;
  value: string;
  line: number;
}

export interface FlowOption {
  label: string;
  next: string;
}

export interface FlowNode {
  id: string;
  prompt: string;
  options?: FlowOption[];
  resolution?: string | null;
  catalogue_key?: string | null;
}

export interface AttachmentMeta {
  id: string;
  filename: string;
  content_type: string;
  size_bytes: number;
  sha256: string;
  scan_status: "clean" | "quarantined" | "unscanned";
  uploaded_by: string;
  created_at: string;
}

export interface AiPolicy {
  enabled: boolean;
  provider_url: string | null;
  model: string;
  has_api_key: boolean;
  allow_restricted: boolean;
  allowed_tools: string[];
  max_actions_per_day: number;
}

export interface AiActionProposal {
  id: string;
  tool: "comment_draft" | "set_priority" | "assign_case" | "draft_kb";
  arguments: Record<string, unknown>;
  rationale: string;
  proposed_by: string;
  status: "pending" | "approved" | "rejected";
  decided_by: string | null;
  decided_at: string | null;
  created_at: string;
}

export interface GuidedFlow {
  id: string;
  key: string;
  title: string;
  description: string;
  department: string;
  department_name: string;
  fallback_catalogue_key?: string | null;
  start_node: string;
  nodes: FlowNode[];
  published: boolean;
}

export interface ScheduledRequest {
  id: string;
  catalogue_key: string;
  subject: string;
  description: string;
  requester: string;
  interval_days: number | null;
  next_run_at: string;
  last_run_at: string | null;
  active: boolean;
}

export interface FederationPeer {
  id: string;
  peer_key: string;
  name: string;
  remote_tenant: string;
  default_catalogue_key: string;
  endpoint_url: string | null;
  active: boolean;
  created_at?: string;
}

export interface FederatedLink {
  id: string;
  peer_key: string;
  peer_name: string;
  direction: "outbound" | "inbound";
  mode: "co_own" | "warm_transfer" | "child";
  remote_tenant: string;
  remote_case_id: string;
  remote_case_number: number | null;
  remote_status: string;
  last_synced_at: string;
}

export interface AssetDependency {
  id: string;
  tag: string;
  name: string;
  kind: string;
  relation: string;
}

export interface AssetDependencies {
  depends_on: AssetDependency[];
  depended_on_by: AssetDependency[];
}

export interface AuditAnchor {
  tenant: string;
  entries: number;
  last_seq: number;
  tail_hash: string | null;
  last_at_micros: number;
  anchored_at: string;
}

export interface StatusNotice {
  id: string;
  title: string;
  body: string;
  severity: "info" | "maintenance" | "degraded" | "outage";
  active: boolean;
  created_by: string;
  created_at: string;
}

export interface TriageSuggestion {
  /** Whether the tenant has similar-wording suggestions on. */
  semantic_enabled: boolean;
  /** Cases that share words with the text: wording, not meaning. */
  semantic_duplicates: {
    id: string;
    number: number;
    kind: string;
    status: Status;
    priority: Priority;
    department: string;
    subject: string;
    similarity: number;
  }[];
  suggested_catalogue: {
    key: string;
    name: string;
    department: string;
    kind: string;
    priority: Priority;
  } | null;
  suggested_articles: {
    id: string;
    title: string;
    department: string | null;
  }[];
  similar_cases: {
    id: string;
    number: number;
    kind: string;
    status: Status;
    priority: Priority;
    department: string;
    subject: string;
    resolved_at: string | null;
    latest_public_note: string | null;
  }[];
}

export interface Runbook {
  id: string;
  key: string;
  title: string;
  description: string;
  department: string;
  steps: Step[];
  created_at?: string;
}

export interface ExternalConnector {
  id: string;
  key: string;
  name: string;
  system_kind: "hris" | "erp" | "crm" | "idp" | "ipaas" | "custom";
  endpoint_url: string;
  allowed_departments: string[];
  active: boolean;
  created_at?: string;
}

export interface ChangeCalendarItem {
  id: string;
  number: number;
  department: string;
  status: Status;
  priority: Priority;
  change_type: "standard" | "normal" | "emergency" | null;
  planned_start: string;
  planned_end: string;
  subject: string;
}

export interface ChangeFreeze {
  id: string;
  name: string;
  starts_at: string;
  ends_at: string;
  reason: string;
}

export interface ChangeCalendar {
  changes: ChangeCalendarItem[];
  freezes: ChangeFreeze[];
}

export interface ChangeScheduleResult {
  change_type: "standard" | "normal" | "emergency";
  planned_start: string;
  planned_end: string;
  conflicts: {
    freezes: {
      id: string;
      name: string;
      starts_at: string;
      ends_at: string;
      reason: string;
    }[];
    asset_overlaps: {
      case_id: string;
      case_number: number;
      asset_tag: string;
      planned_start: string;
      planned_end: string;
      subject: string;
    }[];
    /** Overlapping changes the caller cannot see: counted, not described. */
    hidden_asset_overlaps: number;
  };
}

export interface DsarExport {
  subject: string;
  exported_at: string;
  profile: Record<string, unknown> | null;
  cases: Record<string, unknown>[];
  restricted_departments_omitted: string[];
  audit_events_count: number;
}
