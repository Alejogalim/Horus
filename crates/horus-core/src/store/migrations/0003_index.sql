-- Search, links and tags. Everything here is derived from page content and
-- rebuilt on this device whenever a page changes; none of it is synced.

CREATE INDEX pages_by_parent ON pages (parent_id) WHERE deleted_at IS NULL;

-- One row per indexed page. `indexed_at` is the page's updated_at when it was
-- indexed, so a page is stale exactly when the two differ.
CREATE TABLE page_index (
    page_id    TEXT PRIMARY KEY NOT NULL REFERENCES pages(id),
    indexed_at INTEGER NOT NULL
);

CREATE VIRTUAL TABLE page_fts USING fts5(
    page_id UNINDEXED,
    title,
    body,
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TABLE page_links (
    source_id TEXT NOT NULL REFERENCES pages(id),
    target_id TEXT NOT NULL,
    PRIMARY KEY (source_id, target_id)
) WITHOUT ROWID;
CREATE INDEX page_links_by_target ON page_links (target_id);

CREATE TABLE page_tags (
    page_id TEXT NOT NULL REFERENCES pages(id),
    tag     TEXT NOT NULL,
    PRIMARY KEY (page_id, tag)
) WITHOUT ROWID;
CREATE INDEX page_tags_by_tag ON page_tags (tag);
