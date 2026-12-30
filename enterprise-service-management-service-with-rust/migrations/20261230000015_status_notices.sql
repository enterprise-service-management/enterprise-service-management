-- Opt-in public service-status / outage advisories displayed on the self-service portal (spec §9).
-- Explicitly published by staff/admins; never auto-exposes internal or restricted case subjects.

CREATE TABLE status_notices (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
    title text NOT NULL,
    body text NOT NULL,
    severity text NOT NULL CHECK (severity IN ('info', 'maintenance', 'degraded', 'outage')),
    active boolean NOT NULL DEFAULT true,
    created_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE status_notices ENABLE ROW LEVEL SECURITY;
ALTER TABLE status_notices FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON status_notices
    USING (tenant = current_setting('esm.tenant'))
    WITH CHECK (tenant = current_setting('esm.tenant'));
GRANT SELECT, INSERT, UPDATE, DELETE ON status_notices TO esm_app;
