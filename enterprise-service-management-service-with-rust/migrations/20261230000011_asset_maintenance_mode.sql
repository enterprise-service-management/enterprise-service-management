-- Maintenance mode flag on assets for planned servicing windows and alert suppression.
ALTER TABLE assets ADD COLUMN maintenance_mode boolean NOT NULL DEFAULT false;
