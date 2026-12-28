-- A task keeps its original approver across workflow revisions.
ALTER TABLE tasks ADD COLUMN approver text CHECK (approver IS NULL OR kind = 'approval');

CREATE TABLE approval_cover (
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  department_id uuid NOT NULL REFERENCES departments,
  delegator text NOT NULL,
  deputy text NOT NULL CHECK (deputy <> delegator),
  starts_at timestamptz NOT NULL,
  ends_at timestamptz NOT NULL CHECK (ends_at > starts_at),
  UNIQUE (tenant, department_id, delegator));
ALTER TABLE approval_cover ENABLE ROW LEVEL SECURITY;
ALTER TABLE approval_cover FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON approval_cover USING (tenant = current_setting('esm.tenant', true))
  WITH CHECK (tenant = current_setting('esm.tenant', true));
GRANT SELECT, INSERT, UPDATE, DELETE ON approval_cover TO esm_app;

-- Additional restriction for named approvals. Callers also check department and requester.
CREATE FUNCTION approval_allowed(dept uuid, principal text, who text) RETURNS boolean
LANGUAGE sql STABLE SECURITY INVOKER AS $$
  SELECT principal IS NULL OR principal = who OR EXISTS (
    SELECT 1 FROM approval_cover
    WHERE department_id = dept AND delegator = principal AND deputy = who
      AND starts_at <= statement_timestamp() AND statement_timestamp() < ends_at)
$$;

-- Store the principal as the assignment on approval notices. Resolve cover at read time.
CREATE OR REPLACE FUNCTION notify_ready_task() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'INSERT' OR OLD.state IS DISTINCT FROM NEW.state THEN
    INSERT INTO notifications (case_id, kind, task_department, assignee)
      VALUES (NEW.case_id, CASE WHEN NEW.kind = 'approval' THEN 'approval.ready' ELSE 'task.ready' END,
              NEW.department_id, NEW.approver);
  END IF;
  RETURN NEW;
END $$;

CREATE OR REPLACE FUNCTION inbox_for(who text, teams jsonb) RETURNS SETOF notifications
LANGUAGE sql STABLE SECURITY INVOKER AS $$
  SELECT n.* FROM notifications n
    JOIN cases c ON c.id = n.case_id
    JOIN departments d ON d.id = coalesce(n.task_department, c.department_id)
   WHERE n.comment_author IS DISTINCT FROM who
     AND ((c.requester = who AND n.kind IN ('case.created','case.status_changed','case.priority_changed','case.commented'))
       OR (teams ? d.key AND CASE WHEN n.kind = 'approval.ready'
           THEN c.requester <> who AND approval_allowed(n.task_department, n.assignee, who)
           ELSE n.assignee IS NULL OR n.assignee = who END))
$$;
