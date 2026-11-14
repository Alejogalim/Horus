-- The Projects mirror keeps only what a Projects request needs to
-- authenticate an app while the vault is locked: its id, name, token hash,
-- scopes, cloud switch and revoked flag. The vault remains the registry; this
-- table must not grow into a second copy of it.
--
-- Rebuilt rather than altered, because SQLite cannot drop columns in place on
-- every version Horus supports. Existing rows carry over.

CREATE TABLE apps_trimmed (
    id            TEXT PRIMARY KEY NOT NULL,
    name          TEXT NOT NULL,
    -- The SHA-256 of the token; never the token.
    token_hash    BLOB NOT NULL UNIQUE,
    scopes        TEXT NOT NULL,
    cloud_allowed INTEGER NOT NULL DEFAULT 0,
    revoked_at    INTEGER
);

INSERT INTO apps_trimmed (id, name, token_hash, scopes, cloud_allowed, revoked_at)
SELECT id, name, token_hash, scopes, cloud_allowed, revoked_at FROM apps;

DROP TABLE apps;
ALTER TABLE apps_trimmed RENAME TO apps;
