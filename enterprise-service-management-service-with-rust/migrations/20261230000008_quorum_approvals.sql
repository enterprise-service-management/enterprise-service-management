-- Multi-level & N-of-M quorum approval policies (spec §6.4, §9).

ALTER TABLE tasks
    ADD COLUMN quorum integer NOT NULL DEFAULT 1 CHECK (quorum >= 1),
    ADD COLUMN approvers jsonb NOT NULL DEFAULT '[]'::jsonb;

CREATE TABLE task_votes (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant text NOT NULL DEFAULT current_setting('esm.tenant') REFERENCES tenants,
    task_id uuid NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    voter text NOT NULL,
    decision text NOT NULL CHECK (decision IN ('approve', 'reject')),
    note text,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant, task_id, voter)
);

CREATE INDEX task_votes_task ON task_votes (tenant, task_id);

ALTER TABLE task_votes ENABLE ROW LEVEL SECURITY;
ALTER TABLE task_votes FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_only ON task_votes
    USING (tenant = current_setting('esm.tenant'))
    WITH CHECK (tenant = current_setting('esm.tenant'));
GRANT SELECT, INSERT, UPDATE, DELETE ON task_votes TO esm_app;
