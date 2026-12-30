-- Guided troubleshooting / interactive decision-tree self-service flows (spec §6.8, §9).

CREATE TABLE guided_flows (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
    key text NOT NULL,
    title text NOT NULL,
    description text NOT NULL DEFAULT '',
    department_id uuid NOT NULL REFERENCES departments(id),
    fallback_catalogue_key text,
    start_node text NOT NULL,
    nodes jsonb NOT NULL,
    published boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant, key)
);

ALTER TABLE guided_flows ENABLE ROW LEVEL SECURITY;
ALTER TABLE guided_flows FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON guided_flows
    USING (tenant = current_setting('esm.tenant'))
    WITH CHECK (tenant = current_setting('esm.tenant'));
GRANT SELECT, INSERT, UPDATE, DELETE ON guided_flows TO esm_app;
