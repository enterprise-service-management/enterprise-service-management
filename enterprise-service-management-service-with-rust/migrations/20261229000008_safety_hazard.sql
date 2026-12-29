-- Operational safety & hazard risk scoring on cases (likelihood x severity).
ALTER TABLE cases
  ADD COLUMN hazard_likelihood smallint CHECK (hazard_likelihood BETWEEN 1 AND 5),
  ADD COLUMN hazard_severity smallint CHECK (hazard_severity BETWEEN 1 AND 5),
  ADD COLUMN hazard_summary text;
