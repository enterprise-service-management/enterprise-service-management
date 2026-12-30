-- Signed cross-entity federation brokering (spec §9, OQ-6).
-- Never weakens forced PostgreSQL RLS: every peer allow-list and federated link is scoped to one tenant.

CREATE TABLE federation_peers (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
    peer_key text NOT NULL,
    name text NOT NULL,
    remote_tenant text NOT NULL,
    default_catalogue_key text NOT NULL,
    endpoint_url text,
    secret text NOT NULL,
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant, peer_key)
);

CREATE TABLE federated_links (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
    case_id uuid NOT NULL REFERENCES cases(id) ON DELETE CASCADE,
    peer_id uuid NOT NULL REFERENCES federation_peers(id) ON DELETE CASCADE,
    direction text NOT NULL CHECK (direction IN ('outbound', 'inbound')),
    mode text NOT NULL CHECK (mode IN ('co_own', 'warm_transfer', 'child')),
    remote_tenant text NOT NULL,
    remote_case_id text NOT NULL,
    remote_case_number bigint,
    remote_status text NOT NULL DEFAULT 'new',
    last_synced_at timestamptz NOT NULL DEFAULT now(),
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant, peer_id, remote_case_id)
);

CREATE INDEX federated_links_case ON federated_links (tenant, case_id);

ALTER TABLE federation_peers ENABLE ROW LEVEL SECURITY;
ALTER TABLE federation_peers FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON federation_peers
    USING (tenant = current_setting('esm.tenant'))
    WITH CHECK (tenant = current_setting('esm.tenant'));
GRANT SELECT, INSERT, UPDATE, DELETE ON federation_peers TO esm_app;

ALTER TABLE federated_links ENABLE ROW LEVEL SECURITY;
ALTER TABLE federated_links FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON federated_links
    USING (tenant = current_setting('esm.tenant'))
    WITH CHECK (tenant = current_setting('esm.tenant'));
GRANT SELECT, INSERT, UPDATE, DELETE ON federated_links TO esm_app;
