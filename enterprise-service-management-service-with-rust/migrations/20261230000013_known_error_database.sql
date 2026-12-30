-- Known Error Database (KEDB) flag and approved workaround on problem cases (spec §9).

ALTER TABLE cases
    ADD COLUMN known_error boolean NOT NULL DEFAULT false,
    ADD COLUMN workaround text;
