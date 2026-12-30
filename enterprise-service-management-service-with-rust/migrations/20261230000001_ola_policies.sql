-- Operational Level Agreements (OLAs): internal task handoff targets per department and priority.
CREATE TABLE ola_policies (
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  department_id uuid NOT NULL REFERENCES departments,
  priority text NOT NULL CHECK (priority IN ('low','normal','high','urgent')),
  target_minutes integer NOT NULL CHECK (target_minutes > 0),
  calendar jsonb,
  PRIMARY KEY (tenant, department_id, priority));
ALTER TABLE ola_policies ENABLE ROW LEVEL SECURITY;
ALTER TABLE ola_policies FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON ola_policies USING (tenant = current_setting('esm.tenant', true))
  WITH CHECK (tenant = current_setting('esm.tenant', true));
GRANT SELECT, INSERT, UPDATE, DELETE ON ola_policies TO esm_app;

ALTER TABLE tasks ADD COLUMN ola_due_at timestamptz;
