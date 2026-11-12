-- M0 schema. Synced tables follow the section 5 rules: UUIDv7 text primary
-- keys, an hlc and device_id on every row, soft deletes via deleted_at.
-- Timestamps are Unix milliseconds.

CREATE TABLE pages (
    id             TEXT PRIMARY KEY NOT NULL,
    parent_id      TEXT REFERENCES pages(id),
    title          TEXT NOT NULL DEFAULT '',
    icon           TEXT,
    position       TEXT NOT NULL DEFAULT 'a0',
    project_id     TEXT,
    schema_version INTEGER NOT NULL DEFAULT 1,
    created_at     INTEGER NOT NULL,
    updated_at     INTEGER NOT NULL,
    hlc            TEXT NOT NULL,
    device_id      TEXT NOT NULL,
    deleted_at     INTEGER
);

-- Compacted Yjs state, at most one row per page.
CREATE TABLE page_docs (
    id         TEXT PRIMARY KEY NOT NULL,
    page_id    TEXT NOT NULL UNIQUE REFERENCES pages(id),
    state      BLOB NOT NULL,
    hlc        TEXT NOT NULL,
    device_id  TEXT NOT NULL,
    deleted_at INTEGER
);

-- Append-only Yjs updates since the last compaction.
CREATE TABLE page_updates (
    id          TEXT PRIMARY KEY NOT NULL,
    page_id     TEXT NOT NULL REFERENCES pages(id),
    seq         INTEGER NOT NULL,
    update_data BLOB NOT NULL,
    hlc         TEXT NOT NULL,
    device_id   TEXT NOT NULL,
    deleted_at  INTEGER,
    UNIQUE (page_id, seq)
);

-- Device-local preferences; never synced.
CREATE TABLE settings (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);
