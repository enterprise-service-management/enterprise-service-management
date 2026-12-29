-- Retired assets cannot be attached to new cases, while existing attachments remain.
ALTER TABLE assets ADD COLUMN retired boolean NOT NULL DEFAULT false;
