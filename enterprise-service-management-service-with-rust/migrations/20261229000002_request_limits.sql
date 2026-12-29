-- Short-lived operational counters. A database crash may start new windows.
CREATE UNLOGGED TABLE request_windows (
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  subject text NOT NULL,
  bucket text NOT NULL CHECK (bucket IN ('read', 'write')),
  resets_at timestamptz NOT NULL,
  hits bigint NOT NULL,
  PRIMARY KEY (tenant, subject, bucket));
CREATE INDEX request_windows_expiry ON request_windows (tenant, resets_at);

-- Keep the id through case erasure so an immediate retry cannot recreate the case.
-- Never store the request, response, or key itself.
CREATE TABLE request_receipts (
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  key_hash bytea NOT NULL,
  input_hash bytea NOT NULL,
  case_id uuid NOT NULL,
  expires_at timestamptz NOT NULL DEFAULT (clock_timestamp() + interval '24 hours'),
  PRIMARY KEY (tenant, key_hash));
CREATE INDEX request_receipts_expiry ON request_receipts (tenant, expires_at);

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['request_windows','request_receipts'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', t);
    EXECUTE format('CREATE POLICY tenant_only ON %I USING (tenant = current_setting(''esm.tenant'', true)) WITH CHECK (tenant = current_setting(''esm.tenant'', true))', t);
    EXECUTE format('GRANT SELECT, INSERT, UPDATE, DELETE ON %I TO esm_app', t);
  END LOOP;
END $$;
