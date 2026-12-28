-- SLA targets stand still while a case waits (spec §6.6).
ALTER TABLE cases
  ADD COLUMN waiting_since timestamptz,
  -- Time already spent waiting: working minutes, for new targets; clock seconds, for warnings.
  ADD COLUMN paused_minutes int NOT NULL DEFAULT 0,
  ADD COLUMN paused_seconds bigint NOT NULL DEFAULT 0;
UPDATE cases SET waiting_since = now() WHERE status = 'waiting';
