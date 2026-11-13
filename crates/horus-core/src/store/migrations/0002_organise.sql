-- Pinning and trash for pages, and projects.

ALTER TABLE pages ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;
-- Set when a trashed page's content was removed for good. The row stays as a
-- tombstone so the deletion can sync.
ALTER TABLE pages ADD COLUMN purged_at INTEGER;

CREATE INDEX pages_by_project ON pages (project_id) WHERE deleted_at IS NULL;

CREATE TABLE projects (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    hlc        TEXT NOT NULL,
    device_id  TEXT NOT NULL,
    deleted_at INTEGER
);

-- Where a project's folder lives on this device. Device-local, never synced:
-- the same project can sit at a different path on another machine.
CREATE TABLE project_folders (
    project_id TEXT PRIMARY KEY NOT NULL REFERENCES projects(id),
    path       TEXT NOT NULL
);
