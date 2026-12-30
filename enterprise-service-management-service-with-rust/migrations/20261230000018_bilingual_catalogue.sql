-- Statutory multilingual parity fields on service catalogue items (spec §6.7, OQ-7).

ALTER TABLE catalogue_items
    ADD COLUMN secondary_name text,
    ADD COLUMN secondary_description text,
    ADD COLUMN translation_stale boolean NOT NULL DEFAULT false;

CREATE INDEX idx_catalogue_items_bilingual_fts ON catalogue_items
    USING gin (
        to_tsvector(
            'simple',
            coalesce(name, '') || ' ' || coalesce(description, '') || ' ' ||
            coalesce(secondary_name, '') || ' ' || coalesce(secondary_description, '')
        )
    );
