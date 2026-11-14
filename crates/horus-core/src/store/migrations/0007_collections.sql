-- Collections: structured life data whose entries are ordinary Life pages.

-- One row per collection. A built-in collection carries its kind (tasks,
-- people, journal, reading, expenses) and is created once; a collection the
-- owner makes has `built_in` null. Private collections keep all their entries
-- away from every paired app, whatever the app's scopes.
CREATE TABLE collections (
    id          TEXT PRIMARY KEY NOT NULL,
    name        TEXT NOT NULL,
    icon        TEXT,
    description TEXT,
    built_in    TEXT,
    private     INTEGER NOT NULL DEFAULT 0,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    hlc         TEXT NOT NULL,
    device_id   TEXT NOT NULL,
    deleted_at  INTEGER
);
-- A built-in kind exists at most once, even after a soft delete.
CREATE UNIQUE INDEX collections_by_built_in
    ON collections (built_in) WHERE built_in IS NOT NULL AND deleted_at IS NULL;
CREATE INDEX collections_by_live ON collections (deleted_at);
CREATE INDEX collections_by_private ON collections (private) WHERE private = 1;

-- Fields belong to a collection and are referenced by id from entry_values, so
-- renaming a field never touches a stored value. `options` is JSON: the choices
-- of a select or multi-select field (id, name, colour) and `include_time` for a
-- date field. `link_collection_id` narrows a link field to one collection; null
-- means any entry.
CREATE TABLE collection_fields (
    id                 TEXT PRIMARY KEY NOT NULL,
    collection_id      TEXT NOT NULL REFERENCES collections(id),
    name               TEXT NOT NULL,
    type               TEXT NOT NULL,
    position           INTEGER NOT NULL,
    options            TEXT NOT NULL DEFAULT '{}',
    link_collection_id TEXT,
    created_at         INTEGER NOT NULL,
    updated_at         INTEGER NOT NULL,
    hlc                TEXT NOT NULL,
    device_id          TEXT NOT NULL,
    deleted_at         INTEGER
);
CREATE INDEX collection_fields_by_collection
    ON collection_fields (collection_id, position) WHERE deleted_at IS NULL;

-- One typed value of one entry. `value` is JSON, validated in Rust against the
-- field's type: a string for text/date/URL, a number, a boolean, a choice id, an
-- array of choice ids, or a target entry id for a link.
CREATE TABLE entry_values (
    entry_id   TEXT NOT NULL REFERENCES pages(id),
    field_id   TEXT NOT NULL REFERENCES collection_fields(id),
    value      TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (entry_id, field_id)
) WITHOUT ROWID;
CREATE INDEX entry_values_by_field ON entry_values (field_id);

-- Saved named views: a filter, a sort and how to draw the collection (table or
-- board grouped by a select field). Stored per collection in the vault.
CREATE TABLE collection_views (
    id            TEXT PRIMARY KEY NOT NULL,
    collection_id TEXT NOT NULL REFERENCES collections(id),
    name          TEXT NOT NULL,
    position      INTEGER NOT NULL,
    options       TEXT NOT NULL DEFAULT '{}',
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL,
    hlc           TEXT NOT NULL,
    device_id     TEXT NOT NULL,
    deleted_at    INTEGER
);
CREATE INDEX collection_views_by_collection
    ON collection_views (collection_id, position) WHERE deleted_at IS NULL;

-- An entry is a normal page (Yjs body, title, children, index, search). The
-- collection it belongs to is the only difference; such pages are left out of
-- the ordinary page tree and shown under their collection instead.
ALTER TABLE pages ADD COLUMN collection_id TEXT REFERENCES collections(id);
CREATE INDEX pages_by_collection
    ON pages (collection_id) WHERE collection_id IS NOT NULL AND deleted_at IS NULL;
