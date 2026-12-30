-- Persist canonical signed envelope body and delivery backoff on connector_runs for background HTTP dispatch.

ALTER TABLE connector_runs
    ADD COLUMN body text NOT NULL DEFAULT '{}',
    ADD COLUMN next_attempt_at timestamptz NOT NULL DEFAULT now(),
    ADD COLUMN delivered_at timestamptz;
