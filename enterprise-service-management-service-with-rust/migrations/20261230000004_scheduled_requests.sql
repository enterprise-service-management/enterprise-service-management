-- Scheduled recurring service requests and one-off expiry triggers (contracts, licences, right-to-work).
CREATE TABLE scheduled_requests (
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  catalogue_key text NOT NULL,
  subject text NOT NULL,
  description text NOT NULL DEFAULT '',
  form jsonb NOT NULL DEFAULT '{}'::jsonb,
  requester text NOT NULL,
  interval_days integer CHECK (interval_days IS NULL OR interval_days BETWEEN 1 AND 3650),
  next_run_at timestamptz NOT NULL,
  active boolean NOT NULL DEFAULT true,
  last_run_at timestamptz,
  created_at timestamptz NOT NULL DEFAULT now());
ALTER TABLE scheduled_requests ENABLE ROW LEVEL SECURITY;
ALTER TABLE scheduled_requests FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON scheduled_requests USING (tenant = current_setting('esm.tenant', true))
  WITH CHECK (tenant = current_setting('esm.tenant', true));
GRANT SELECT, INSERT, UPDATE, DELETE ON scheduled_requests TO esm_app;
