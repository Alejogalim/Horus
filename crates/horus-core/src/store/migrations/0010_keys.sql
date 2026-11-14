-- Keys: passwords, API keys and secure notes, in the encrypted vault only.
--
-- Secrets stay in the `secret` column (SQLCipher encrypts the whole database)
-- and are never placed in the search index, embeddings, change feed or any
-- export. The door has no route to this table and a test proves it.

CREATE TABLE keys (
    id                TEXT PRIMARY KEY NOT NULL,
    name              TEXT NOT NULL,
    kind              TEXT NOT NULL CHECK (kind IN ('password', 'api_key', 'note')),
    username          TEXT,
    url               TEXT,
    secret            TEXT NOT NULL,
    notes             TEXT,
    -- The future "used by <source>" marker (slice 3.5). Kept now so a source
    -- can mark its own secret later without a migration.
    used_by           TEXT,
    -- Last Have I Been Pwned answer, remembered so a warning survives a
    -- restart. A count and a time only: never a hash or a secret.
    breach_count      INTEGER,
    breach_checked_at INTEGER,
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL,
    hlc               TEXT NOT NULL,
    device_id         TEXT NOT NULL,
    deleted_at        INTEGER
);

CREATE INDEX keys_live_by_name ON keys (name) WHERE deleted_at IS NULL;
CREATE INDEX keys_trash ON keys (deleted_at) WHERE deleted_at IS NOT NULL;
