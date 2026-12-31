-- A draft made from a case stays tied to it: hidden with a restricted department and erased with
-- the case (spec §6.12, §6.15).
ALTER TABLE knowledge_articles ADD COLUMN source_case_id uuid;
CREATE INDEX knowledge_articles_source ON knowledge_articles (tenant, source_case_id)
  WHERE source_case_id IS NOT NULL;

-- Drafts made before this are found in the audit log. Row security is lifted for the owner only
-- inside this migration's transaction, so that every tenant's rows are read.
ALTER TABLE knowledge_articles NO FORCE ROW LEVEL SECURITY;
ALTER TABLE audit_log NO FORCE ROW LEVEL SECURITY;
ALTER TABLE cases NO FORCE ROW LEVEL SECURITY;
UPDATE knowledge_articles a SET source_case_id = c.id
  FROM audit_log l JOIN cases c ON c.tenant = l.tenant AND c.id::text = l.detail->>'source_case_id'
  WHERE l.action = 'article.created' AND l.tenant = a.tenant AND l.subject = a.id::text;
ALTER TABLE knowledge_articles FORCE ROW LEVEL SECURITY;
ALTER TABLE audit_log FORCE ROW LEVEL SECURITY;
ALTER TABLE cases FORCE ROW LEVEL SECURITY;

-- Runs only when the case row has really gone. A published article was reviewed by a person and
-- stays, no longer tied to the case.
CREATE FUNCTION erase_case_drafts() RETURNS trigger LANGUAGE plpgsql SECURITY INVOKER AS $$
BEGIN
  DELETE FROM knowledge_articles WHERE source_case_id = OLD.id AND NOT published;
  UPDATE knowledge_articles SET source_case_id = NULL WHERE source_case_id = OLD.id;
  RETURN OLD;
END $$;
CREATE TRIGGER erase_case_drafts AFTER DELETE ON cases
  FOR EACH ROW EXECUTE FUNCTION erase_case_drafts();
