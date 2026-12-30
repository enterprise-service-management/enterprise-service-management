-- Directory metadata & Active Offer language skills synced via SCIM 2.0.
ALTER TABLE users
  ADD COLUMN preferred_language text NOT NULL DEFAULT 'en',
  ADD COLUMN languages text[] NOT NULL DEFAULT ARRAY['en']::text[],
  ADD COLUMN department text,
  ADD COLUMN location text,
  ADD COLUMN manager text;
