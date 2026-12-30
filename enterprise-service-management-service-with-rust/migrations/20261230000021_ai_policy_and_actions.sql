-- Opt-in tenant-owned AI/LLM policy and human-in-the-loop guardrailed agentic actions (spec §6.9, OQ-3).
-- Default OFF (`enabled = false`); restricted cases strictly excluded unless `allow_restricted = true`.

CREATE TABLE ai_policies (
    tenant text PRIMARY KEY DEFAULT current_setting('esm.tenant') REFERENCES tenants,
    enabled boolean NOT NULL DEFAULT false,
    provider_url text,
    model text NOT NULL DEFAULT '',
    api_key text,
    allow_restricted boolean NOT NULL DEFAULT false,
    allowed_tools jsonb NOT NULL DEFAULT '[]'::jsonb,
    max_actions_per_day integer NOT NULL DEFAULT 50 CHECK (max_actions_per_day BETWEEN 1 AND 10000),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE ai_action_proposals (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
    case_id uuid NOT NULL REFERENCES cases(id) ON DELETE CASCADE,
    tool text NOT NULL CHECK (tool IN ('comment_draft', 'set_priority', 'assign_case', 'draft_kb')),
    arguments jsonb NOT NULL DEFAULT '{}'::jsonb,
    rationale text NOT NULL DEFAULT '',
    proposed_by text NOT NULL,
    status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'approved', 'rejected')),
    decided_by text,
    decided_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX ai_action_proposals_case ON ai_action_proposals (tenant, case_id, created_at DESC);

ALTER TABLE ai_policies ENABLE ROW LEVEL SECURITY;
ALTER TABLE ai_policies FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON ai_policies
    USING (tenant = current_setting('esm.tenant'))
    WITH CHECK (tenant = current_setting('esm.tenant'));
GRANT SELECT, INSERT, UPDATE, DELETE ON ai_policies TO esm_app;

ALTER TABLE ai_action_proposals ENABLE ROW LEVEL SECURITY;
ALTER TABLE ai_action_proposals FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON ai_action_proposals
    USING (tenant = current_setting('esm.tenant'))
    WITH CHECK (tenant = current_setting('esm.tenant'));
GRANT SELECT, INSERT, UPDATE, DELETE ON ai_action_proposals TO esm_app;
