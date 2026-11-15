-- Inbox: connector notifications and message threads, plus per-channel sync
-- state so a failed inbox poll does not mark the schedule as failed.

CREATE TABLE source_sync_state (
    source_id      TEXT NOT NULL REFERENCES sources(id),
    channel        TEXT NOT NULL,
    status         TEXT NOT NULL DEFAULT 'idle',
    status_message TEXT,
    last_sync_at   INTEGER,
    last_ok_at     INTEGER,
    updated_at     INTEGER NOT NULL,
    hlc            TEXT NOT NULL,
    device_id      TEXT NOT NULL,
    PRIMARY KEY (source_id, channel)
);

CREATE TABLE notifications (
    id          TEXT PRIMARY KEY NOT NULL,
    source_id   TEXT NOT NULL REFERENCES sources(id),
    external_id TEXT NOT NULL,
    title       TEXT NOT NULL,
    body        TEXT,
    url         TEXT,
    posted_at   TEXT NOT NULL,
    posted_ms   INTEGER NOT NULL,
    seen_at     INTEGER,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    hlc         TEXT NOT NULL,
    device_id   TEXT NOT NULL,
    deleted_at  INTEGER,
    UNIQUE (source_id, external_id)
);

CREATE INDEX notifications_by_source_posted
    ON notifications (source_id, posted_ms DESC)
    WHERE deleted_at IS NULL;

CREATE TABLE messages (
    id              TEXT PRIMARY KEY NOT NULL,
    source_id       TEXT NOT NULL REFERENCES sources(id),
    external_id     TEXT NOT NULL,
    thread_id       TEXT NOT NULL,
    sender          TEXT,
    subject         TEXT,
    body            TEXT,
    sent_at         TEXT NOT NULL,
    sent_ms         INTEGER NOT NULL,
    url             TEXT,
    source_unread   INTEGER NOT NULL DEFAULT 0,
    has_attachments INTEGER NOT NULL DEFAULT 0,
    seen_at         INTEGER,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL,
    hlc             TEXT NOT NULL,
    device_id       TEXT NOT NULL,
    deleted_at      INTEGER,
    UNIQUE (source_id, external_id)
);

CREATE INDEX messages_by_source_sent
    ON messages (source_id, sent_ms DESC)
    WHERE deleted_at IS NULL;
