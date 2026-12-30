-- Opt-in local semantic duplicate-ticket detection (zero external API, tenant-isolated under forced RLS).

ALTER TABLE tenants
    ADD COLUMN semantic_dedup_enabled boolean NOT NULL DEFAULT false;

ALTER TABLE cases
    ADD COLUMN semantic_vector real[];
