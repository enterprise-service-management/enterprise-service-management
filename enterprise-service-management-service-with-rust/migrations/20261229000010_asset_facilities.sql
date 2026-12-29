-- Facilities & field-equipment metadata on assets (site, building, maintenance window, access clearance).
ALTER TABLE assets
  ADD COLUMN site text,
  ADD COLUMN building text,
  ADD COLUMN maintenance_window text,
  ADD COLUMN access_clearance text;
