-- Life polish: sibling order, and templates stored in the vault.
--
-- `pages.position` has existed since 0001 but was never written. Existing
-- rows get deterministic keys now, one per group of siblings, so the order a
-- fresh checkout shows is the order pages were created in. Rows are keyed so
-- that a later insert between two neighbours only writes one row: the
-- fractional index lives in Rust (`domain::order`).
WITH ordered AS (
    SELECT id,
           ROW_NUMBER() OVER (PARTITION BY COALESCE(parent_id, '') ORDER BY id) AS n
    FROM pages
    WHERE deleted_at IS NULL
)
UPDATE pages
SET position = printf('V%05dX', (SELECT n FROM ordered WHERE ordered.id = pages.id))
WHERE deleted_at IS NULL;

CREATE INDEX pages_by_sibling ON pages (parent_id, position) WHERE deleted_at IS NULL;

-- A template is a saved page tree, kept in the vault so it syncs and is
-- encrypted like everything else. Its pages hold full Yjs state, so a new page
-- made from one is a plain copy rather than a live reference.
CREATE TABLE page_templates (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    hlc        TEXT NOT NULL,
    device_id  TEXT NOT NULL,
    deleted_at INTEGER
);

CREATE TABLE page_template_pages (
    template_id TEXT NOT NULL REFERENCES page_templates(id),
    -- The page's id inside the snapshot; a new id is issued on instantiation.
    id          TEXT NOT NULL,
    parent_id   TEXT,
    title       TEXT NOT NULL,
    icon        TEXT,
    position    TEXT NOT NULL,
    state       BLOB NOT NULL,
    PRIMARY KEY (template_id, id)
) WITHOUT ROWID;
