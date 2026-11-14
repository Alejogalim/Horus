-- Documents: the owner's files, stored encrypted in `files/` beside the vault.
--
-- Metadata lives here, inside the encrypted vault. The bytes live in one blob
-- per version, each encrypted in chunks under a random per-file key wrapped by
-- the vault's file key (see `domain::documents::filestore`). Rows follow the
-- synced-table rules: UUIDv7 ids, an hlc and device_id, soft deletes.

CREATE TABLE document_folders (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    parent_id  TEXT REFERENCES document_folders(id),
    position   TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    hlc        TEXT NOT NULL,
    device_id  TEXT NOT NULL,
    deleted_at INTEGER
);
CREATE INDEX document_folders_by_parent ON document_folders (parent_id)
    WHERE deleted_at IS NULL;

CREATE TABLE documents (
    id              TEXT PRIMARY KEY NOT NULL,
    name            TEXT NOT NULL,
    kind            TEXT NOT NULL,
    mime            TEXT NOT NULL,
    -- Size of the original file in bytes.
    size            INTEGER NOT NULL,
    -- The version number of the bytes a preview and an export use.
    current_version INTEGER NOT NULL,
    folder_id       TEXT REFERENCES document_folders(id),
    private         INTEGER NOT NULL DEFAULT 0,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL,
    deleted_at      INTEGER,
    purged_at       INTEGER,
    hlc             TEXT NOT NULL,
    device_id       TEXT NOT NULL
);
CREATE INDEX documents_live_by_name ON documents (name) WHERE deleted_at IS NULL;
CREATE INDEX documents_by_folder ON documents (folder_id) WHERE deleted_at IS NULL;
CREATE INDEX documents_trash ON documents (deleted_at) WHERE deleted_at IS NOT NULL;

CREATE TABLE document_versions (
    id          TEXT PRIMARY KEY NOT NULL,
    document_id TEXT NOT NULL REFERENCES documents(id),
    number      INTEGER NOT NULL,
    size        INTEGER NOT NULL,
    -- SHA-256 of the plaintext, so an identical save-back makes no version.
    sha256      TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    source      TEXT NOT NULL CHECK (source IN ('import', 'external_edit', 'restore')),
    UNIQUE (document_id, number)
);
CREATE INDEX document_versions_by_document ON document_versions (document_id, number DESC);

CREATE TABLE document_tags (
    document_id TEXT NOT NULL REFERENCES documents(id),
    tag         TEXT NOT NULL,
    PRIMARY KEY (document_id, tag)
) WITHOUT ROWID;
CREATE INDEX document_tags_by_tag ON document_tags (tag);

-- Extracted plain text, a cache of the current version. `version_number`
-- lets a new version mark the entry stale without comparing text.
CREATE TABLE document_text (
    document_id    TEXT PRIMARY KEY NOT NULL REFERENCES documents(id),
    version_number INTEGER NOT NULL,
    text           TEXT NOT NULL,
    chars          INTEGER NOT NULL,
    truncated      INTEGER NOT NULL DEFAULT 0,
    extracted_at   INTEGER NOT NULL
);

-- Full-text search over names and extracted text, beside `page_fts`. A
-- separate table because a document is not a page and must never appear in a
-- Life tool's answers.
CREATE VIRTUAL TABLE document_fts USING fts5(
    document_id UNINDEXED,
    name,
    body,
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TABLE document_index (
    document_id    TEXT PRIMARY KEY NOT NULL REFERENCES documents(id),
    indexed_at     INTEGER NOT NULL,
    version_number INTEGER NOT NULL
);

-- Search by meaning, mirroring `page_chunks` for documents. No foreign key to
-- `pages`: a document is its own kind of source.
CREATE TABLE document_embeddings (
    document_id    TEXT PRIMARY KEY NOT NULL REFERENCES documents(id),
    model          TEXT NOT NULL,
    indexed_at     INTEGER NOT NULL,
    version_number INTEGER NOT NULL,
    chunk_count    INTEGER NOT NULL
);
CREATE TABLE document_chunks (
    document_id TEXT NOT NULL REFERENCES documents(id),
    position    INTEGER NOT NULL,
    text        TEXT NOT NULL,
    text_hash   TEXT NOT NULL,
    vector      BLOB NOT NULL,
    PRIMARY KEY (document_id, position)
) WITHOUT ROWID;
