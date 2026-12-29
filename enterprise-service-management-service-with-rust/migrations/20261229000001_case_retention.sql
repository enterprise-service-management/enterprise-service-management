-- No tenant starts deleting cases on upgrade.
ALTER TABLE departments ADD COLUMN retention_days integer NOT NULL DEFAULT 0
  CHECK (retention_days BETWEEN 0 AND 36500);
ALTER TABLE cases ADD COLUMN legal_hold boolean NOT NULL DEFAULT false;

-- Prevent retries and references to erased conversations without keeping addresses or headers.
CREATE TABLE erased_mail (
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  fingerprint bytea NOT NULL,
  PRIMARY KEY (tenant, fingerprint));
ALTER TABLE erased_mail ENABLE ROW LEVEL SECURITY;
ALTER TABLE erased_mail FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON erased_mail USING (tenant = current_setting('esm.tenant', true))
  WITH CHECK (tenant = current_setting('esm.tenant', true));
GRANT SELECT, INSERT ON erased_mail TO esm_app;
GRANT DELETE ON case_mail, notifications TO esm_app;
-- Cascade through the tenant-qualified key, including any concurrently committed receipt.
ALTER TABLE notification_reads
  DROP CONSTRAINT notification_reads_tenant_notification_id_fkey,
  ADD FOREIGN KEY (tenant, notification_id) REFERENCES notifications (tenant, id) ON DELETE CASCADE;

CREATE INDEX case_events_retention ON case_events (tenant, case_id, status, at DESC);
CREATE INDEX comments_retention ON comments (tenant, case_id, created_at DESC);
CREATE INDEX mail_by_case ON case_mail (tenant, case_id);
CREATE INDEX links_by_target ON case_links (tenant, to_case);
CREATE INDEX notifications_by_case ON notifications (tenant, case_id);
CREATE INDEX reads_by_notification ON notification_reads (tenant, notification_id);

-- Hold and policy changes serialize with erasure per tenant. Preserve both ends of a held link.
CREATE FUNCTION case_erasable(c cases) RETURNS boolean LANGUAGE sql STABLE SECURITY INVOKER AS $$
  SELECT c.status IN ('closed','cancelled','rejected') AND NOT c.legal_hold
    AND NOT EXISTS (SELECT 1 FROM case_mail m WHERE m.case_id = c.id
                    AND m.outbound_comment IS NOT NULL AND m.delivered_at IS NULL)
    AND NOT EXISTS (
      SELECT 1 FROM case_links l JOIN cases other
        ON other.id = CASE WHEN l.from_case = c.id THEN l.to_case ELSE l.from_case END
      WHERE (l.from_case = c.id OR l.to_case = c.id) AND other.legal_hold)
$$;

-- Require a recorded terminal event. A missing event must never make a case eligible.
CREATE FUNCTION retention_due(c cases, days integer) RETURNS boolean LANGUAGE sql STABLE SECURITY INVOKER AS $$
  SELECT days > 0 AND case_erasable(c)
    AND (SELECT max(e.at) FROM case_events e WHERE e.case_id = c.id AND e.status = c.status)
        <= statement_timestamp() - days * interval '24 hours'
    AND NOT EXISTS (SELECT 1 FROM comments m WHERE m.case_id = c.id
                    AND m.created_at > statement_timestamp() - days * interval '24 hours')
$$;

-- Both deletion paths go through this guard under the application's tenant role.
-- Remove children in foreign key order. Never rewrite a request or its audit history.
CREATE FUNCTION erase_case_records() RETURNS trigger LANGUAGE plpgsql SECURITY INVOKER AS $$
BEGIN
  IF NOT case_erasable(OLD) THEN RETURN NULL; END IF;
  INSERT INTO erased_mail (fingerprint)
    SELECT sha256(convert_to(message_id, 'UTF8')) FROM case_mail WHERE case_id = OLD.id;
  DELETE FROM case_mail WHERE case_id = OLD.id;
  DELETE FROM notifications WHERE case_id = OLD.id;
  DELETE FROM comments WHERE case_id = OLD.id;
  DELETE FROM tasks WHERE case_id = OLD.id;
  DELETE FROM case_events WHERE case_id = OLD.id;
  DELETE FROM escalations WHERE case_id = OLD.id;
  DELETE FROM case_links WHERE from_case = OLD.id OR to_case = OLD.id;
  DELETE FROM case_assets WHERE case_id = OLD.id;
  RETURN OLD;
END $$;
CREATE TRIGGER erase_case_records BEFORE DELETE ON cases
  FOR EACH ROW EXECUTE FUNCTION erase_case_records();
