-- Which schedule reminders the owner has already been shown, so a reminder
-- fires once per session even across a lock and unlock. The key is
-- `<event id>:<kind>`; rows for events that no longer exist are pruned.

CREATE TABLE reminders_fired (
    key      TEXT PRIMARY KEY NOT NULL,
    fired_at INTEGER NOT NULL
);
