-- PostgreSQL tsvector full-text search GIN indexes using the language-agnostic 'simple' config.
CREATE INDEX idx_catalogue_items_fts ON catalogue_items
  USING gin (to_tsvector('simple', coalesce(name, '') || ' ' || coalesce(description, '')));
CREATE INDEX idx_knowledge_articles_fts ON knowledge_articles
  USING gin (to_tsvector('simple', coalesce(title, '') || ' ' || coalesce(body, '')));
CREATE INDEX idx_cases_fts ON cases
  USING gin (to_tsvector('simple', coalesce(subject, '') || ' ' || coalesce(description, '')));
