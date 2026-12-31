-- A reply that Microsoft Graph keeps refusing is given up, visibly, and no longer counts as pending.
ALTER TABLE case_mail
  ADD COLUMN send_failures integer NOT NULL DEFAULT 0,
  ADD COLUMN failed_at timestamptz;

CREATE OR REPLACE FUNCTION case_erasable(c cases) RETURNS boolean LANGUAGE sql STABLE SECURITY INVOKER AS $$
  SELECT c.status IN ('closed','cancelled','rejected') AND NOT c.legal_hold
    AND NOT EXISTS (SELECT 1 FROM case_mail m WHERE m.case_id = c.id
                    AND m.outbound_comment IS NOT NULL AND m.delivered_at IS NULL
                    AND m.failed_at IS NULL)
    AND NOT EXISTS (
      SELECT 1 FROM case_links l JOIN cases other
        ON other.id = CASE WHEN l.from_case = c.id THEN l.to_case ELSE l.from_case END
      WHERE (l.from_case = c.id OR l.to_case = c.id) AND other.legal_hold)
$$;
