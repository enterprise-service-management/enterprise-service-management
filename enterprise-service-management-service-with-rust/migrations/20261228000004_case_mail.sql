-- Inbound receipts and queued replies share one tenant-local Message-ID namespace.
-- Only the case or its comment holds the body.
CREATE TABLE case_mail (
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  message_id text NOT NULL,
  case_id uuid NOT NULL REFERENCES cases,
  gateway text NOT NULL,
  mailbox text NOT NULL,
  user_id uuid NOT NULL REFERENCES users,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  outbound_comment uuid UNIQUE REFERENCES comments,
  in_reply_to text,
  claimed_until timestamptz,
  delivered_at timestamptz,
  UNIQUE (tenant, message_id),
  CHECK ((outbound_comment IS NULL) = (in_reply_to IS NULL)));
CREATE INDEX mail_inbound ON case_mail (tenant, case_id, created_at DESC)
  WHERE outbound_comment IS NULL;
CREATE INDEX mail_pending ON case_mail (tenant, gateway, created_at)
  WHERE outbound_comment IS NOT NULL AND delivered_at IS NULL;
ALTER TABLE case_mail ENABLE ROW LEVEL SECURITY;
ALTER TABLE case_mail FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON case_mail USING (tenant = current_setting('esm.tenant', true))
  WITH CHECK (tenant = current_setting('esm.tenant', true));
GRANT SELECT, INSERT, UPDATE ON case_mail TO esm_app;
