-- Pages that link to a schedule event. Derived from page content and rebuilt
-- on this device whenever a page changes; the event's id is a UUIDv5 of the
-- source's external id, so it survives re-syncs and renames. Rows for events
-- that no longer exist are simply never joined back in.

CREATE TABLE event_links (
    page_id  TEXT NOT NULL REFERENCES pages(id),
    event_id TEXT NOT NULL,
    PRIMARY KEY (page_id, event_id)
) WITHOUT ROWID;
CREATE INDEX event_links_by_event ON event_links (event_id);
