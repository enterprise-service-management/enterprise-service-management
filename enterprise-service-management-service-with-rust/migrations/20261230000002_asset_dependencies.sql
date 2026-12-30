-- Lightweight directed dependencies between assets for multi-asset impact analysis.
CREATE TABLE asset_dependencies (
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  asset_id uuid NOT NULL REFERENCES assets ON DELETE CASCADE,
  depends_on_id uuid NOT NULL REFERENCES assets ON DELETE CASCADE,
  relation text NOT NULL DEFAULT 'depends_on' CHECK (relation IN ('depends_on','hosted_on','powered_by','connected_to')),
  PRIMARY KEY (tenant, asset_id, depends_on_id),
  CHECK (asset_id <> depends_on_id));
ALTER TABLE asset_dependencies ENABLE ROW LEVEL SECURITY;
ALTER TABLE asset_dependencies FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON asset_dependencies USING (tenant = current_setting('esm.tenant', true))
  WITH CHECK (tenant = current_setting('esm.tenant', true));
GRANT SELECT, INSERT, UPDATE, DELETE ON asset_dependencies TO esm_app;
