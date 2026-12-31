-- When a step became ready, which is when its department could start on it (spec §6.13).
ALTER TABLE tasks ADD COLUMN ready_at timestamptz;

CREATE FUNCTION stamp_task_ready() RETURNS trigger LANGUAGE plpgsql SECURITY INVOKER AS $$
BEGIN
  IF NEW.state = 'ready' AND (TG_OP = 'INSERT' OR OLD.state <> 'ready') THEN
    NEW.ready_at := now();
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER tasks_ready BEFORE INSERT OR UPDATE OF state ON tasks
  FOR EACH ROW EXECUTE FUNCTION stamp_task_ready();

-- For steps from before: the last of the steps it waited for, else the case itself. Row security is
-- lifted for the owner only inside this migration's transaction, so that every tenant's rows are read.
ALTER TABLE tasks NO FORCE ROW LEVEL SECURITY;
ALTER TABLE cases NO FORCE ROW LEVEL SECURITY;
UPDATE tasks t SET ready_at = greatest(c.created_at,
    (SELECT max(d.completed_at) FROM tasks d WHERE d.case_id = t.case_id AND t.depends_on ? d.key))
  FROM cases c WHERE c.id = t.case_id AND t.state <> 'pending';
ALTER TABLE tasks FORCE ROW LEVEL SECURITY;
ALTER TABLE cases FORCE ROW LEVEL SECURITY;
