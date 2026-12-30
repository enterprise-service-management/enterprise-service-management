-- Reusable agent operational runbooks with step checklists and approval gates (spec §9).

CREATE TABLE runbooks (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
    key text NOT NULL,
    title text NOT NULL,
    description text NOT NULL DEFAULT '',
    department_id uuid NOT NULL REFERENCES departments(id),
    steps jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant, key)
);

ALTER TABLE runbooks ENABLE ROW LEVEL SECURITY;
ALTER TABLE runbooks FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON runbooks
    USING (tenant = current_setting('esm.tenant'))
    WITH CHECK (tenant = current_setting('esm.tenant'));
GRANT SELECT, INSERT, UPDATE, DELETE ON runbooks TO esm_app;
