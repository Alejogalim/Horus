-- Search by meaning: local embeddings of page text, stored encrypted with the
-- vault. Nothing here syncs; a page edit, a trash or a model change rebuilds it
-- on this device, exactly like the full-text index.

-- The model the vectors below belong to. One row, replaced when the model
-- changes; a different model wipes every chunk so no two models mix.
CREATE TABLE embedding_state (
    model     TEXT PRIMARY KEY NOT NULL,
    dimension INTEGER NOT NULL,
    built_at  INTEGER NOT NULL
);

-- One row per indexed page. `indexed_at` is the page's updated_at when its
-- chunks were written, so staleness is a comparison rather than a content scan.
CREATE TABLE page_embeddings (
    page_id     TEXT PRIMARY KEY NOT NULL REFERENCES pages(id),
    model       TEXT NOT NULL,
    indexed_at  INTEGER NOT NULL,
    chunk_count INTEGER NOT NULL
);

-- The chunks themselves. The text is kept so a hit can show its best matching
-- chunk; the vector is a blob of little-endian f32s. Both live only inside the
-- encrypted database: no vector file is ever written outside it.
CREATE TABLE page_chunks (
    page_id   TEXT NOT NULL REFERENCES pages(id),
    position  INTEGER NOT NULL,
    text      TEXT NOT NULL,
    text_hash TEXT NOT NULL,
    vector    BLOB NOT NULL,
    PRIMARY KEY (page_id, position)
) WITHOUT ROWID;

-- The change feed: one row per mutation, in order. `seq` is the opaque cursor.
-- Never content and never a title: an id, a kind and a time.
CREATE TABLE page_changes (
    seq     INTEGER PRIMARY KEY AUTOINCREMENT,
    page_id TEXT NOT NULL,
    kind    TEXT NOT NULL,
    at      INTEGER NOT NULL
);
