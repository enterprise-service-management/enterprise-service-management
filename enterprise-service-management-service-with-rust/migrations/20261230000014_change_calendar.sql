-- Change Calendar fields on change cases and tenant change-freeze / blackout windows (spec §9).

ALTER TABLE cases
    ADD COLUMN change_type text CHECK (change_type IS NULL OR change_type IN ('standard', 'normal', 'emergency')),
    ADD COLUMN planned_start timestamptz,
    ADD COLUMN planned_end timestamptz,
    ADD CONSTRAINT change_window_order CHECK (
        planned_end IS NULL OR planned_start IS NULL OR planned_end > planned_start
    );

CREATE TABLE change_freezes (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
    name text NOT NULL,
    starts_at timestamptz NOT NULL,
    ends_at timestamptz NOT NULL CHECK (ends_at > starts_at),
    reason text NOT NULL DEFAULT '',
    created_at timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE change_freezes ENABLE ROW LEVEL SECURITY;
ALTER TABLE change_freezes FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON change_freezes
    USING (tenant = current_setting('esm.tenant'))
    WITH CHECK (tenant = current_setting('esm.tenant'));
GRANT SELECT, INSERT, UPDATE, DELETE ON change_freezes TO esm_app;
