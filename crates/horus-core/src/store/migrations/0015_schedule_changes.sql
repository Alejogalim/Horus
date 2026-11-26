-- What changed at a schedule sync. Rows are appended by Horus after it
-- compares a fresh list_events answer against the events it already stored.
-- A bulk re-import (first sync, or many adds and removes at once) becomes one
-- `bulk` row instead of dozens of individual ones.

CREATE TABLE schedule_changes (
    id          TEXT PRIMARY KEY NOT NULL,
    source_id   TEXT NOT NULL REFERENCES sources(id),
    kind        TEXT NOT NULL, -- added, removed, moved or bulk
    external_id TEXT,
    title       TEXT,
    from_value  TEXT,
    to_value    TEXT,
    detected_at INTEGER NOT NULL,
    hlc         TEXT NOT NULL,
    device_id   TEXT NOT NULL
);

CREATE INDEX schedule_changes_by_source
    ON schedule_changes (source_id, detected_at DESC);

-- The covered window of the last good sync, so a removed event is only
-- counted when it fell inside the window both syncs answered for.
ALTER TABLE sources ADD COLUMN covered_from TEXT;
ALTER TABLE sources ADD COLUMN covered_to TEXT;
