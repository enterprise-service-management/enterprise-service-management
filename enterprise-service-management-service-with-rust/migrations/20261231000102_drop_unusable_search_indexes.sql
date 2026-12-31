-- The application role reads under forced row-level security, where PostgreSQL will not pass `@@` to
-- an index because its function is not leakproof. These indexes cost every write and served no read.
-- Search reads the tenant's rows, as it did before; row-level security is not relaxed.
DROP INDEX IF EXISTS idx_catalogue_items_fts;
DROP INDEX IF EXISTS idx_knowledge_articles_fts;
DROP INDEX IF EXISTS idx_cases_fts;
DROP INDEX IF EXISTS idx_catalogue_items_bilingual_fts;
