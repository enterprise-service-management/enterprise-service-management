-- External system-of-record signed outbound connectors & idempotent run log (spec §9, OQ-4).

CREATE TABLE connectors (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
    key text NOT NULL,
    name text NOT NULL,
    system_kind text NOT NULL CHECK (system_kind IN ('hris', 'erp', 'crm', 'idp', 'ipaas', 'custom')),
    endpoint_url text NOT NULL,
    secret text NOT NULL,
    allowed_departments jsonb NOT NULL DEFAULT '[]'::jsonb,
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant, key)
);

CREATE TABLE connector_runs (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
    connector_id uuid NOT NULL REFERENCES connectors(id) ON DELETE CASCADE,
    case_id uuid NOT NULL REFERENCES cases(id) ON DELETE CASCADE,
    idempotency_key text NOT NULL,
    action text NOT NULL,
    status text NOT NULL CHECK (status IN ('queued', 'succeeded', 'failed')),
    attempts integer NOT NULL DEFAULT 1,
    timestamp_secs bigint NOT NULL,
    signature text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant, connector_id, idempotency_key)
);

ALTER TABLE connectors ENABLE ROW LEVEL SECURITY;
ALTER TABLE connectors FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON connectors
    USING (tenant = current_setting('esm.tenant'))
    WITH CHECK (tenant = current_setting('esm.tenant'));
GRANT SELECT, INSERT, UPDATE, DELETE ON connectors TO esm_app;

ALTER TABLE connector_runs ENABLE ROW LEVEL SECURITY;
ALTER TABLE connector_runs FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON connector_runs
    USING (tenant = current_setting('esm.tenant'))
    WITH CHECK (tenant = current_setting('esm.tenant'));
GRANT SELECT, INSERT, UPDATE, DELETE ON connector_runs TO esm_app;
