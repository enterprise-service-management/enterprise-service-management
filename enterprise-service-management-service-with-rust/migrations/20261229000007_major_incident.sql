-- Major incident flag on cases (spec §6.3, HaloITSM lessons).
ALTER TABLE cases ADD COLUMN major_incident boolean NOT NULL DEFAULT false;
