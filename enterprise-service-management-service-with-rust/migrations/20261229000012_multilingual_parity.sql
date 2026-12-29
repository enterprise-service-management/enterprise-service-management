-- Statutory multilingual parity fields (tenant language pair, bilingual KB with stale detection, case language).
ALTER TABLE tenants
  ADD COLUMN primary_language text NOT NULL DEFAULT 'en',
  ADD COLUMN secondary_language text;

ALTER TABLE knowledge_articles
  ADD COLUMN secondary_title text,
  ADD COLUMN secondary_body text,
  ADD COLUMN translation_stale boolean NOT NULL DEFAULT false;

ALTER TABLE cases
  ADD COLUMN language text NOT NULL DEFAULT 'en';
