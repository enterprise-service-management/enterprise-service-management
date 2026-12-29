-- Department-owned agent macros / canned responses (spec §6.3).
CREATE TABLE agent_macros (
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  department_id uuid NOT NULL REFERENCES departments,
  name text NOT NULL,
  body text NOT NULL,
  target_status text CHECK (target_status IN ('in_progress', 'waiting', 'resolved')),
  internal boolean NOT NULL DEFAULT false,
  created_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant, department_id, name));
ALTER TABLE agent_macros ENABLE ROW LEVEL SECURITY;
ALTER TABLE agent_macros FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON agent_macros USING (tenant = current_setting('esm.tenant', true))
  WITH CHECK (tenant = current_setting('esm.tenant', true));
GRANT SELECT, INSERT, UPDATE, DELETE ON agent_macros TO esm_app;
