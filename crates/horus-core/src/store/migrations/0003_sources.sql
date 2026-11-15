-- Connector-backed sources (Vklass first) and the events they mirror.
-- Rows carry the same hlc/device_id/deleted_at sync envelope as pages so a
-- later sync engine can merge them without another migration.

CREATE TABLE sources (
    id             TEXT PRIMARY KEY NOT NULL,
    connector_id   TEXT NOT NULL,
    display_name   TEXT NOT NULL,
    settings       TEXT NOT NULL DEFAULT '{}',
    status         TEXT NOT NULL DEFAULT 'idle',
    status_message TEXT,
    last_sync_at   INTEGER,
    last_ok_at     INTEGER,
    created_at     INTEGER NOT NULL,
    updated_at     INTEGER NOT NULL,
    hlc            TEXT NOT NULL,
    device_id      TEXT NOT NULL,
    deleted_at     INTEGER
);

CREATE TABLE events (
    id                TEXT PRIMARY KEY NOT NULL,
    source_id         TEXT NOT NULL REFERENCES sources(id),
    external_id       TEXT NOT NULL,
    title             TEXT NOT NULL,
    all_day           INTEGER NOT NULL DEFAULT 0,
    start_at          TEXT NOT NULL,
    end_at            TEXT,
    start_date        TEXT NOT NULL,
    start_ms          INTEGER NOT NULL,
    end_ms            INTEGER,
    kind              TEXT NOT NULL,
    cancelled         INTEGER NOT NULL DEFAULT 0,
    location          TEXT,
    description       TEXT,
    url               TEXT,
    source_updated_at TEXT,
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL,
    hlc               TEXT NOT NULL,
    device_id         TEXT NOT NULL,
    deleted_at        INTEGER,
    UNIQUE (source_id, external_id)
);

CREATE INDEX events_by_source_start
    ON events (source_id, start_ms)
    WHERE deleted_at IS NULL;
