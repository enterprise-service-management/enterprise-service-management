-- Which departments' cases an audit entry is about, kept beside the log so that reading it can
-- respect restricted departments (spec §6.10). The log itself is never changed.
CREATE TABLE audit_scopes (
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  seq bigint NOT NULL,
  department_id uuid NOT NULL,
  PRIMARY KEY (tenant, seq, department_id),
  FOREIGN KEY (tenant, seq) REFERENCES audit_log (tenant, seq));
ALTER TABLE audit_scopes ENABLE ROW LEVEL SECURITY;
ALTER TABLE audit_scopes FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON audit_scopes
  USING (tenant = current_setting('esm.tenant', true))
  WITH CHECK (tenant = current_setting('esm.tenant', true));
GRANT SELECT, INSERT ON audit_scopes TO esm_app;
CREATE INDEX audit_log_by_subject ON audit_log (tenant, subject);

-- Every record id an entry names, resolved to the case it belongs to.
CREATE FUNCTION audit_departments(subject text, detail jsonb) RETURNS SETOF uuid
LANGUAGE sql STABLE SECURITY INVOKER AS $$
  WITH ids AS (
    SELECT ref::uuid AS id FROM (
      SELECT subject AS ref
      UNION
      SELECT v #>> '{}' FROM jsonb_path_query(detail, 'lax $.** ? (@.type() == "string")') AS v
    ) refs
    WHERE ref ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
  ), about AS (
    SELECT c.id FROM cases c JOIN ids USING (id)
    UNION SELECT a.case_id FROM attachments a JOIN ids USING (id)
    UNION SELECT k.source_case_id FROM knowledge_articles k JOIN ids USING (id)
    UNION SELECT k.source_case_id FROM attachments a JOIN ids USING (id)
      JOIN knowledge_articles k ON k.id = a.article_id
    UNION SELECT p.case_id FROM ai_action_proposals p JOIN ids USING (id)
    UNION SELECT r.case_id FROM connector_runs r JOIN ids USING (id)
    UNION SELECT l.case_id FROM federated_links l JOIN ids USING (id)
    UNION SELECT m.case_id FROM case_mail m JOIN ids USING (id)
  )
  SELECT c.department_id FROM cases c WHERE c.id IN (SELECT about.id FROM about)
  UNION
  -- What an earlier entry was about stays so once the record itself is erased.
  SELECT s.department_id FROM ids
    JOIN audit_log l ON l.subject = ids.id::text
    JOIN audit_scopes s ON s.tenant = l.tenant AND s.seq = l.seq
$$;

-- The entries `reader`, who works in `members`, may not attribute. `salted`: the entry's hash
-- cannot be used to guess what it says.
CREATE FUNCTION audit_hidden(members jsonb, reader text) RETURNS TABLE (seq bigint, salted boolean)
LANGUAGE sql STABLE SECURITY INVOKER AS $$
  SELECT DISTINCT a.seq, a.detail ? 'salt'
  FROM audit_scopes s JOIN audit_log a ON a.tenant = s.tenant AND a.seq = s.seq
  LEFT JOIN departments d ON d.id = s.department_id
  WHERE coalesce(d.restricted, true) AND NOT coalesce(members ? d.key, false) AND a.actor <> reader
$$;

-- Entries written before this migration.
DO $$ DECLARE t text; e record; BEGIN
  FOR t IN SELECT id FROM tenants LOOP
    PERFORM set_config('esm.tenant', t, true);
    FOR e IN SELECT seq, action, subject, detail FROM audit_log WHERE tenant = t ORDER BY seq LOOP
      INSERT INTO audit_scopes (tenant, seq, department_id)
        SELECT t, e.seq, d FROM audit_departments(e.subject, e.detail) AS d;
      -- A case already erased: its creation names the catalogue item, and so the department.
      IF NOT FOUND AND e.action = 'case.created' THEN
        INSERT INTO audit_scopes (tenant, seq, department_id)
          SELECT t, e.seq, i.department_id FROM catalogue_items i
          WHERE i.tenant = t AND i.key = e.detail->>'catalogue';
      END IF;
    END LOOP;
  END LOOP;
END $$;
