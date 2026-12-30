-- Tenant-level fallback default SLA policies per priority (spec §6.6, §9).
-- Used automatically whenever a case's (department, priority) has no explicit row in `sla_policies`.

CREATE TABLE default_sla_policies (
    tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
    priority text NOT NULL CHECK (priority IN ('low', 'normal', 'high', 'urgent')),
    response_minutes integer NOT NULL CHECK (response_minutes >= 0),
    resolve_minutes integer NOT NULL CHECK (resolve_minutes >= 0),
    warn_percent integer NOT NULL DEFAULT 80 CHECK (warn_percent BETWEEN 1 AND 99),
    calendar jsonb,
    PRIMARY KEY (tenant, priority)
);

ALTER TABLE default_sla_policies ENABLE ROW LEVEL SECURITY;
ALTER TABLE default_sla_policies FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON default_sla_policies
    USING (tenant = current_setting('esm.tenant'))
    WITH CHECK (tenant = current_setting('esm.tenant'));
GRANT SELECT, INSERT, UPDATE, DELETE ON default_sla_policies TO esm_app;
