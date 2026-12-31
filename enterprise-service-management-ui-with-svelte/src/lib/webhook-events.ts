// Must match EVENTS in the service's src/routes/admin.rs.
export const WEBHOOK_EVENTS = [
  "case.created",
  "case.status_changed",
  "case.satisfaction.low",
  "task.completed",
  "approval.decided",
  "sla.escalated",
];
