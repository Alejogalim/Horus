-- The plain Projects store (projects.db), beside the vault.
--
-- Nothing here is encrypted: agents read and write projects all the time, and
-- they must keep working while the vault is locked. These rows are local to
-- this device; projects are not part of the synced vault.

CREATE TABLE projects (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

-- Where a project's folder lives on this device. Device-local.
CREATE TABLE project_folders (
    project_id TEXT PRIMARY KEY NOT NULL REFERENCES projects(id),
    path       TEXT NOT NULL
);

-- New project notes are plain Markdown an agent may write. Older notes stay in
-- Life as encrypted pages and are shown by the screens while unlocked.
CREATE TABLE project_notes (
    id         TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id),
    title      TEXT NOT NULL,
    markdown   TEXT NOT NULL,
    -- The app that wrote it, when an agent did. Null for the owner's own note.
    origin_app TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX project_notes_by_project ON project_notes (project_id, updated_at DESC);

-- A tag on a project node. `target` names the node:
--   project | folder:<rel> | file:<rel> | note:<id> | tour:<id>
CREATE TABLE project_tags (
    project_id TEXT NOT NULL REFERENCES projects(id),
    target     TEXT NOT NULL,
    tag        TEXT NOT NULL,
    origin_app TEXT,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (project_id, target, tag)
) WITHOUT ROWID;
CREATE INDEX project_tags_by_tag ON project_tags (tag);

-- A hand-made connection between two project nodes, same target syntax.
CREATE TABLE project_links (
    id         TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id),
    source     TEXT NOT NULL,
    target     TEXT NOT NULL,
    origin_app TEXT,
    created_at INTEGER NOT NULL,
    UNIQUE (project_id, source, target)
);
CREATE INDEX project_links_by_project ON project_links (project_id);

CREATE TABLE tours (
    id         TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id),
    title      TEXT NOT NULL,
    origin_app TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);
CREATE INDEX tours_by_project ON tours (project_id, updated_at DESC);

CREATE TABLE tour_steps (
    tour_id    TEXT NOT NULL REFERENCES tours(id) ON DELETE CASCADE,
    position   INTEGER NOT NULL,
    -- Relative to the project folder, `/` separated.
    path       TEXT NOT NULL,
    note       TEXT NOT NULL,
    origin_app TEXT,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (tour_id, position)
) WITHOUT ROWID;

-- A tour an agent drafted and the owner has not reviewed yet. Works while the
-- vault is locked; the Inbox shows it once unlocked.
CREATE TABLE pending_tours (
    id         TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id),
    title      TEXT NOT NULL,
    origin_app TEXT NOT NULL,
    -- JSON: [{"path": "src/main.rs", "note": "..."}]
    steps      TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX pending_tours_by_project ON pending_tours (project_id, created_at DESC);

-- What an app added or changed, so the graph can mark it for a day and the
-- side panel can say what each app learned.
CREATE TABLE project_activity (
    id         TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id),
    app_id     TEXT NOT NULL,
    app_name   TEXT NOT NULL,
    -- note | tag | link | tour | tour_step | draft_tour
    kind       TEXT NOT NULL,
    -- The graph node the app touched, e.g. `n:<id>` or `f:<project>:<path>`.
    target     TEXT NOT NULL,
    -- A short readable label for the panel: a note title, "#rust", a path.
    label      TEXT NOT NULL,
    at         INTEGER NOT NULL
);
CREATE INDEX project_activity_by_project ON project_activity (project_id, at DESC);

-- The mirror of vault apps that hold a Projects scope. This is what lets the
-- door authenticate an agent while the vault is locked. It never holds a
-- token, only its SHA-256, and it never holds an app without a Projects scope.
CREATE TABLE apps (
    id            TEXT PRIMARY KEY NOT NULL,
    name          TEXT NOT NULL,
    token_hash    BLOB NOT NULL UNIQUE,
    token_hint    TEXT NOT NULL,
    scopes        TEXT NOT NULL,
    cloud_allowed INTEGER NOT NULL DEFAULT 0,
    created_at    INTEGER NOT NULL,
    last_used_at  INTEGER,
    revoked_at    INTEGER
);

-- Every Projects door request: app, time, tool, item count and result. Never
-- any content and never a file path.
CREATE TABLE projects_door_log (
    id          TEXT PRIMARY KEY NOT NULL,
    app_id      TEXT NOT NULL,
    app_name    TEXT NOT NULL,
    at          INTEGER NOT NULL,
    kind        TEXT NOT NULL,
    name        TEXT NOT NULL,
    item_count  INTEGER NOT NULL DEFAULT 0,
    result_code TEXT NOT NULL
);
CREATE INDEX projects_door_log_by_app ON projects_door_log (app_id, at DESC);

-- Local bookkeeping, including the marker that the one-time move out of the
-- vault finished.
CREATE TABLE settings (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);
