-- The in-Horus Markdown editor saves a document as a new version, so its
-- saves need their own source. SQLite cannot alter a CHECK, so the table is
-- rebuilt with `horus_editor` added to the allowed sources.

CREATE TABLE document_versions_new (
    id          TEXT PRIMARY KEY NOT NULL,
    document_id TEXT NOT NULL REFERENCES documents(id),
    number      INTEGER NOT NULL,
    size        INTEGER NOT NULL,
    -- SHA-256 of the plaintext, so an identical save-back makes no version.
    sha256      TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    source      TEXT NOT NULL CHECK (source IN ('import', 'external_edit', 'horus_editor', 'restore')),
    UNIQUE (document_id, number)
);
INSERT INTO document_versions_new
    (id, document_id, number, size, sha256, created_at, source)
SELECT id, document_id, number, size, sha256, created_at, source
    FROM document_versions;
DROP TABLE document_versions;
ALTER TABLE document_versions_new RENAME TO document_versions;
CREATE INDEX document_versions_by_document ON document_versions (document_id, number DESC);
