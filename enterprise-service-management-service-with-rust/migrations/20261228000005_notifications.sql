-- In-app inbox (§6.14). Store an event once, even when the requester is also an agent.
CREATE TABLE notifications (
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  seq bigint GENERATED ALWAYS AS IDENTITY,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  case_id uuid NOT NULL REFERENCES cases,
  kind text NOT NULL,
  state text,
  task_department uuid REFERENCES departments,
  assignee text,
  comment_author text,
  UNIQUE (tenant, id));
CREATE INDEX notifications_latest ON notifications (tenant, seq DESC);

CREATE TABLE notification_reads (
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  reader text NOT NULL,
  notification_id uuid NOT NULL,
  read_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  PRIMARY KEY (tenant, reader, notification_id),
  FOREIGN KEY (tenant, notification_id) REFERENCES notifications (tenant, id));

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['notifications','notification_reads'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', t);
    EXECUTE format('CREATE POLICY tenant_only ON %I USING (tenant = current_setting(''esm.tenant'', true)) WITH CHECK (tenant = current_setting(''esm.tenant'', true))', t);
    EXECUTE format('GRANT SELECT, INSERT ON %I TO esm_app', t);
  END LOOP;
END $$;

-- All three operations (list, count, mark) use the same audience, under the caller's RLS role.
CREATE FUNCTION inbox_for(who text, teams jsonb) RETURNS SETOF notifications
LANGUAGE sql STABLE SECURITY INVOKER AS $$
  SELECT n.* FROM notifications n
    JOIN cases c ON c.id = n.case_id
    JOIN departments d ON d.id = coalesce(n.task_department, c.department_id)
   WHERE n.comment_author IS DISTINCT FROM who
     AND NOT (n.kind = 'approval.ready' AND c.requester = who)
     AND ((c.requester = who AND n.kind IN ('case.created','case.status_changed','case.priority_changed','case.commented'))
       OR (teams ? d.key AND (n.assignee IS NULL OR n.assignee = who)))
$$;

-- Each source change is audited by its writer. Rollback also removes the notification.
CREATE FUNCTION notify_case_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'INSERT' THEN
    INSERT INTO notifications (case_id, kind) VALUES (NEW.id, 'case.created');
    RETURN NEW;
  END IF;
  IF NEW.status IS DISTINCT FROM OLD.status THEN
    INSERT INTO notifications (case_id, kind, state) VALUES (NEW.id, 'case.status_changed', NEW.status);
  END IF;
  IF NEW.priority IS DISTINCT FROM OLD.priority THEN
    INSERT INTO notifications (case_id, kind, state) VALUES (NEW.id, 'case.priority_changed', NEW.priority);
  END IF;
  IF NEW.assignee IS NOT NULL AND NEW.assignee IS DISTINCT FROM OLD.assignee THEN
    INSERT INTO notifications (case_id, kind, assignee) VALUES (NEW.id, 'case.assigned', NEW.assignee);
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER notify_case_change AFTER INSERT OR UPDATE OF status, priority, assignee ON cases
  FOR EACH ROW EXECUTE FUNCTION notify_case_change();

CREATE FUNCTION notify_public_comment() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  INSERT INTO notifications (case_id, kind, comment_author) VALUES (NEW.case_id, 'case.commented', NEW.author);
  RETURN NEW;
END $$;
CREATE TRIGGER notify_public_comment AFTER INSERT ON comments FOR EACH ROW
  WHEN (NOT NEW.internal) EXECUTE FUNCTION notify_public_comment();

CREATE FUNCTION notify_ready_task() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'INSERT' OR OLD.state IS DISTINCT FROM NEW.state THEN
    INSERT INTO notifications (case_id, kind, task_department)
      VALUES (NEW.case_id, CASE WHEN NEW.kind = 'approval' THEN 'approval.ready' ELSE 'task.ready' END, NEW.department_id);
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER notify_ready_task AFTER INSERT OR UPDATE OF state ON tasks FOR EACH ROW
  WHEN (NEW.state = 'ready') EXECUTE FUNCTION notify_ready_task();

CREATE FUNCTION notify_escalation() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  INSERT INTO notifications (case_id, kind, state) VALUES (NEW.case_id, 'sla.' || NEW.level, NEW.target);
  RETURN NEW;
END $$;
CREATE TRIGGER notify_escalation AFTER INSERT ON escalations FOR EACH ROW EXECUTE FUNCTION notify_escalation();
