-- Short-lived agent viewing/replying presence for collision detection (forced RLS, cascades on case erasure).
CREATE TABLE case_presence (
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  case_id uuid NOT NULL REFERENCES cases ON DELETE CASCADE,
  actor text NOT NULL,
  activity text NOT NULL CHECK (activity IN ('viewing','replying')),
  expires_at timestamptz NOT NULL,
  PRIMARY KEY (tenant, case_id, actor));
ALTER TABLE case_presence ENABLE ROW LEVEL SECURITY;
ALTER TABLE case_presence FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON case_presence USING (tenant = current_setting('esm.tenant', true))
  WITH CHECK (tenant = current_setting('esm.tenant', true));
GRANT SELECT, INSERT, UPDATE, DELETE ON case_presence TO esm_app;
