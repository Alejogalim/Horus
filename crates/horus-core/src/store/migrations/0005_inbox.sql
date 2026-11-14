-- The Inbox: a pinned page where notes written by paired apps wait for the
-- owner to keep or discard them. Which page is the inbox root is stored in
-- `settings` under 'inbox.page_id'; if that page is gone, it is recreated.

-- The app that wrote a page, kept after the owner files the note away.
ALTER TABLE pages ADD COLUMN origin_app TEXT;

-- 1 while a page waits in the Inbox, 0 once it is kept or discarded.
ALTER TABLE pages ADD COLUMN inbox_pending INTEGER NOT NULL DEFAULT 0;

CREATE INDEX pages_by_inbox ON pages (inbox_pending)
    WHERE inbox_pending = 1 AND deleted_at IS NULL;

-- Suggested edits wait in the Inbox against an existing page. They are not
-- pages themselves: accepting one writes a normal Yjs update to the target.
CREATE TABLE inbox_suggestions (
    id                TEXT PRIMARY KEY NOT NULL,
    target_page_id    TEXT NOT NULL REFERENCES pages(id),
    origin_app        TEXT NOT NULL,
    proposal          TEXT NOT NULL,
    -- The target's hybrid logical clock when the suggestion was made, so
    -- accepting it can warn if the page changed since. The clock, not the
    -- millisecond timestamp, so two writes in one millisecond still differ.
    target_hlc        TEXT NOT NULL,
    created_at        INTEGER NOT NULL,
    hlc               TEXT NOT NULL,
    device_id         TEXT NOT NULL
);
CREATE INDEX inbox_suggestions_by_target ON inbox_suggestions (target_page_id);
