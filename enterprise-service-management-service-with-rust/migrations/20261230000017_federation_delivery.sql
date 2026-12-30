-- Persistent outbound queue for background SSRF-safe HTTP federation delivery (spec §8.3, OQ-6).

CREATE TABLE federation_outbox (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
    link_id uuid NOT NULL REFERENCES federated_links(id) ON DELETE CASCADE,
    peer_id uuid NOT NULL REFERENCES federation_peers(id) ON DELETE CASCADE,
    endpoint_url text NOT NULL,
    remote_tenant text NOT NULL,
    payload_raw text NOT NULL,
    status text NOT NULL DEFAULT 'queued' CHECK (status IN ('queued', 'delivered', 'failed')),
    attempts integer NOT NULL DEFAULT 0,
    next_attempt_at timestamptz NOT NULL DEFAULT now(),
    delivered_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX federation_outbox_due ON federation_outbox (tenant, status, next_attempt_at);

ALTER TABLE federation_outbox ENABLE ROW LEVEL SECURITY;
ALTER TABLE federation_outbox FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON federation_outbox
    USING (tenant = current_setting('esm.tenant'))
    WITH CHECK (tenant = current_setting('esm.tenant'));
GRANT SELECT, INSERT, UPDATE, DELETE ON federation_outbox TO esm_app;
