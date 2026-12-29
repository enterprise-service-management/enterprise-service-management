-- Requester satisfaction ratings (spec §6.13). Deleted automatically on case erasure.
CREATE TABLE case_satisfaction (
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  case_id uuid PRIMARY KEY REFERENCES cases ON DELETE CASCADE,
  rating smallint NOT NULL CHECK (rating BETWEEN 1 AND 5),
  recorded_at timestamptz NOT NULL DEFAULT now());
ALTER TABLE case_satisfaction ENABLE ROW LEVEL SECURITY;
ALTER TABLE case_satisfaction FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON case_satisfaction USING (tenant = current_setting('esm.tenant', true))
  WITH CHECK (tenant = current_setting('esm.tenant', true));
GRANT SELECT, INSERT, DELETE ON case_satisfaction TO esm_app;
