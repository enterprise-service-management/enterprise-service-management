-- Initial schema (spec §10). Every tenant table carries `tenant`, filled from the transaction's
-- `esm.tenant` setting, and row-level security confines the `esm_app` role to it.

DO $$ BEGIN CREATE ROLE esm_app NOLOGIN; EXCEPTION WHEN duplicate_object OR unique_violation THEN NULL; END $$;
GRANT esm_app TO CURRENT_USER;

CREATE TABLE tenants (id text PRIMARY KEY, next_case_number bigint NOT NULL DEFAULT 1);

CREATE TABLE departments (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  key text NOT NULL, name text NOT NULL, restricted boolean NOT NULL DEFAULT false,
  UNIQUE (tenant, key));

CREATE TABLE workflows (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  key text NOT NULL, version int NOT NULL, name text NOT NULL, steps jsonb NOT NULL,
  UNIQUE (tenant, key, version));

CREATE TABLE catalogue_items (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  department_id uuid NOT NULL REFERENCES departments,
  key text NOT NULL, name text NOT NULL, description text NOT NULL DEFAULT '',
  kind text NOT NULL DEFAULT 'request' CHECK (kind IN ('request','incident','problem','change')),
  form jsonb NOT NULL, routing jsonb NOT NULL DEFAULT '[]', workflow_key text,
  priority text NOT NULL DEFAULT 'normal' CHECK (priority IN ('low','normal','high','urgent')),
  active boolean NOT NULL DEFAULT true,
  UNIQUE (tenant, key));

CREATE TABLE cases (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  number bigint NOT NULL,
  catalogue_item_id uuid NOT NULL REFERENCES catalogue_items,
  department_id uuid NOT NULL REFERENCES departments,
  kind text NOT NULL, subject text NOT NULL, description text NOT NULL DEFAULT '',
  form_data jsonb NOT NULL, requester text NOT NULL, assignee text,
  queue text NOT NULL, priority text NOT NULL CHECK (priority IN ('low','normal','high','urgent')),
  status text NOT NULL CHECK (status IN ('new','in_progress','waiting','resolved','closed','rejected','cancelled')),
  channel text NOT NULL CHECK (channel IN ('portal','email','chat','slack','api')),
  created_at timestamptz NOT NULL DEFAULT now(),
  first_response_at timestamptz, resolved_at timestamptz, response_due timestamptz, resolve_due timestamptz,
  UNIQUE (tenant, number));
-- What was asked for is fixed once submitted, so an approval always refers to what was approved.
CREATE OR REPLACE FUNCTION refuse_new_content() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.form_data IS DISTINCT FROM OLD.form_data OR NEW.description IS DISTINCT FROM OLD.description
     OR NEW.requester IS DISTINCT FROM OLD.requester THEN
    RAISE EXCEPTION 'the content of a request cannot be changed';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER cases_content_fixed BEFORE UPDATE ON cases FOR EACH ROW EXECUTE FUNCTION refuse_new_content();
CREATE INDEX cases_open ON cases (tenant, department_id, status);
CREATE INDEX cases_requester ON cases (tenant, requester);

CREATE TABLE tasks (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  case_id uuid NOT NULL REFERENCES cases, position int NOT NULL,
  key text NOT NULL, title text NOT NULL, department_id uuid NOT NULL REFERENCES departments,
  kind text NOT NULL CHECK (kind IN ('work','approval')),
  state text NOT NULL CHECK (state IN ('pending','ready','done','rejected','skipped')),
  depends_on jsonb NOT NULL, due_hours int, due_at timestamptz,
  completed_at timestamptz, completed_by text, note text,
  UNIQUE (case_id, key));

CREATE TABLE comments (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  case_id uuid NOT NULL REFERENCES cases, author text NOT NULL, body text NOT NULL,
  internal boolean NOT NULL DEFAULT false, created_at timestamptz NOT NULL DEFAULT now());

CREATE TABLE case_events (
  id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  case_id uuid NOT NULL REFERENCES cases, status text NOT NULL, actor text NOT NULL,
  at timestamptz NOT NULL DEFAULT now());

CREATE TABLE case_links (
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  from_case uuid NOT NULL REFERENCES cases, to_case uuid NOT NULL REFERENCES cases,
  relation text NOT NULL CHECK (relation IN ('relates_to','caused_by','duplicate_of','resolved_by')),
  PRIMARY KEY (from_case, to_case, relation), CHECK (from_case <> to_case));

CREATE TABLE assets (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  tag text NOT NULL, name text NOT NULL, kind text NOT NULL, owner text,
  UNIQUE (tenant, tag));

CREATE TABLE case_assets (
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  case_id uuid NOT NULL REFERENCES cases, asset_id uuid NOT NULL REFERENCES assets,
  PRIMARY KEY (case_id, asset_id));

CREATE TABLE sla_policies (
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  department_id uuid NOT NULL REFERENCES departments,
  priority text NOT NULL CHECK (priority IN ('low','normal','high','urgent')),
  response_minutes int NOT NULL CHECK (response_minutes > 0),
  resolve_minutes int NOT NULL CHECK (resolve_minutes > 0),
  warn_percent int NOT NULL DEFAULT 80 CHECK (warn_percent BETWEEN 1 AND 100),
  calendar jsonb,
  PRIMARY KEY (tenant, department_id, priority));

CREATE TABLE escalations (
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  case_id uuid NOT NULL REFERENCES cases,
  target text NOT NULL CHECK (target IN ('response','resolve')),
  level text NOT NULL CHECK (level IN ('warning','breach')),
  at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (case_id, target, level));

CREATE TABLE knowledge_articles (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  department_id uuid REFERENCES departments, title text NOT NULL, body text NOT NULL,
  published boolean NOT NULL DEFAULT true);

CREATE TABLE deflections (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  asker text NOT NULL, helped boolean, at timestamptz NOT NULL DEFAULT now());

CREATE TABLE users (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  user_name text NOT NULL, external_id text, display_name text NOT NULL DEFAULT '', email text,
  active boolean NOT NULL DEFAULT true,
  UNIQUE (tenant, user_name));

CREATE TABLE audit_log (
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  seq bigint NOT NULL, at_micros bigint NOT NULL, actor text NOT NULL, action text NOT NULL,
  subject text NOT NULL, detail jsonb NOT NULL, prev_hash text NOT NULL, hash text NOT NULL,
  PRIMARY KEY (tenant, seq));

CREATE OR REPLACE FUNCTION refuse_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN RAISE EXCEPTION '% is append-only', TG_TABLE_NAME; END $$;
CREATE TRIGGER audit_log_append_only BEFORE UPDATE OR DELETE ON audit_log FOR EACH ROW EXECUTE FUNCTION refuse_change();
CREATE TRIGGER audit_log_no_truncate BEFORE TRUNCATE ON audit_log EXECUTE FUNCTION refuse_change();
-- A published workflow version is never edited: publish a new version.
CREATE TRIGGER workflows_immutable BEFORE UPDATE ON workflows FOR EACH ROW EXECUTE FUNCTION refuse_change();

CREATE TABLE webhooks (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  url text NOT NULL, secret text NOT NULL, events jsonb NOT NULL);

CREATE TABLE outbox (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
  webhook_id uuid NOT NULL REFERENCES webhooks ON DELETE CASCADE,
  kind text NOT NULL, payload jsonb NOT NULL, attempts int NOT NULL DEFAULT 0,
  next_attempt_at timestamptz NOT NULL DEFAULT now(), delivered_at timestamptz);

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['departments','workflows','catalogue_items','cases','tasks','comments','case_events','case_links','assets','case_assets','sla_policies','escalations','knowledge_articles','deflections','users','audit_log','webhooks','outbox'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', t);
    EXECUTE format('CREATE POLICY tenant_only ON %I USING (tenant = current_setting(''esm.tenant'', true)) WITH CHECK (tenant = current_setting(''esm.tenant'', true))', t);
    EXECUTE format('GRANT SELECT, INSERT, UPDATE, DELETE ON %I TO esm_app', t);
  END LOOP;
END $$;
REVOKE UPDATE, DELETE ON audit_log FROM esm_app;
GRANT SELECT, INSERT, UPDATE ON tenants TO esm_app;
