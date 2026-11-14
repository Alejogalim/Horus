-- The door: apps the owner has paired, what each may read, the access log, and
-- the Private mark on pages.

-- One row per paired app. The token itself is shown once at pairing and never
-- stored: only its SHA-256 hash is, so a copy of the vault cannot be replayed
-- against the door.
CREATE TABLE apps (
    id            TEXT PRIMARY KEY NOT NULL,
    name          TEXT NOT NULL,
    token_hash    BLOB NOT NULL UNIQUE,
    -- The first few characters of the token, so the owner can tell two apps
    -- apart on the Connected apps screen and in the log.
    token_hint    TEXT NOT NULL,
    -- JSON: {"sections": [...], "tags": [...], "subtrees": [...]}
    scopes        TEXT NOT NULL,
    cloud_allowed INTEGER NOT NULL DEFAULT 0,
    created_at    INTEGER NOT NULL,
    last_used_at  INTEGER,
    -- Set by Revoke. A revoked token fails at once: every request looks the
    -- app up again.
    revoked_at    INTEGER
);

-- What each app asked for. Never the content: a tool name, how many items it
-- returned and the result code are enough to answer "what did Claude read?".
CREATE TABLE door_log (
    id          TEXT PRIMARY KEY NOT NULL,
    app_id      TEXT NOT NULL REFERENCES apps(id),
    at          INTEGER NOT NULL,
    -- "tool" now; "resource" once HTTP endpoints name resources of their own.
    kind        TEXT NOT NULL,
    -- The tool name, or the HTTP route for an endpoint that is not a tool.
    name        TEXT NOT NULL,
    item_count  INTEGER NOT NULL DEFAULT 0,
    -- "ok" or one of the door error codes.
    result_code TEXT NOT NULL
);
CREATE INDEX door_log_by_app ON door_log (app_id, at DESC);

-- A page marked Private is invisible to every app, whatever its scopes; the
-- children of a private page are private too. The mark lives on the page so it
-- travels with the page when sync arrives.
ALTER TABLE pages ADD COLUMN private INTEGER NOT NULL DEFAULT 0;
CREATE INDEX pages_by_private ON pages (private) WHERE private = 1;
