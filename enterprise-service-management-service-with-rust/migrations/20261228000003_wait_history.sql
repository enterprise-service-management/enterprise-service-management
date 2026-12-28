-- A later priority can use a different working calendar. Keep each completed
-- wait on its closing event. cases.paused_minutes retains the pre-upgrade credit.
ALTER TABLE case_events ADD COLUMN waited_since timestamptz;
CREATE INDEX case_waits ON case_events (tenant, case_id, id) WHERE waited_since IS NOT NULL;
