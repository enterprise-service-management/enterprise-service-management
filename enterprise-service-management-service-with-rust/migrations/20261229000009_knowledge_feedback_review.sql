-- Knowledge article review dates and helpfulness feedback counters.
ALTER TABLE knowledge_articles
  ADD COLUMN review_due_at date,
  ADD COLUMN helpful_yes integer NOT NULL DEFAULT 0,
  ADD COLUMN helpful_no integer NOT NULL DEFAULT 0;

CREATE TABLE knowledge_feedback (
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  article_id uuid NOT NULL REFERENCES knowledge_articles ON DELETE CASCADE,
  voter text NOT NULL,
  helpful boolean NOT NULL,
  recorded_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (tenant, article_id, voter));
ALTER TABLE knowledge_feedback ENABLE ROW LEVEL SECURITY;
ALTER TABLE knowledge_feedback FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON knowledge_feedback USING (tenant = current_setting('esm.tenant', true))
  WITH CHECK (tenant = current_setting('esm.tenant', true));
GRANT SELECT, INSERT, UPDATE, DELETE ON knowledge_feedback TO esm_app;
