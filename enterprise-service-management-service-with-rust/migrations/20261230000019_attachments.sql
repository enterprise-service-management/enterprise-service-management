-- Tenant-isolated attachments for cases and knowledge articles with malware scan metadata
-- and automatic cascade deletion on case erasure (spec §6.8, §6.15, §12).

CREATE TABLE attachments (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
    case_id uuid REFERENCES cases(id) ON DELETE CASCADE,
    article_id uuid REFERENCES knowledge_articles(id) ON DELETE CASCADE,
    filename text NOT NULL,
    content_type text NOT NULL,
    size_bytes integer NOT NULL CHECK (size_bytes > 0),
    sha256 text NOT NULL,
    scan_status text NOT NULL CHECK (scan_status IN ('clean', 'quarantined', 'unscanned')),
    content bytea NOT NULL,
    uploaded_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((case_id IS NOT NULL) <> (article_id IS NOT NULL))
);

CREATE INDEX attachments_case ON attachments (tenant, case_id);
CREATE INDEX attachments_article ON attachments (tenant, article_id);

ALTER TABLE attachments ENABLE ROW LEVEL SECURITY;
ALTER TABLE attachments FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON attachments
    USING (tenant = current_setting('esm.tenant'))
    WITH CHECK (tenant = current_setting('esm.tenant'));
GRANT SELECT, INSERT, UPDATE, DELETE ON attachments TO esm_app;
