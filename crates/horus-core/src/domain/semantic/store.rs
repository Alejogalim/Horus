//! Where vectors live: the vault's own SQLCipher tables.
//!
//! Chunk text and vectors are rows in the encrypted database, never files, so
//! a copy of the data folder without the key reveals nothing. This module owns
//! the byte format (little-endian f32), the text hash, the model switch and the
//! cheap counts the settings screen shows.

use rusqlite::{params, Connection, OptionalExtension};

use crate::{Error, Result};

/// A vector is stored as raw little-endian f32s. The dimension comes from the
/// model, so a mismatch means a corrupt row rather than a different model.
pub(super) fn vector_to_blob(vector: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(vector.len() * 4);
    for value in vector {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
}

pub(super) fn blob_to_vector(bytes: &[u8], dimension: usize) -> Result<Vec<f32>> {
    if bytes.len() != dimension * 4 {
        return Err(Error::Embedding(
            "a stored vector has the wrong size".into(),
        ));
    }
    Ok(bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect())
}

/// SHA-256 of a chunk's text, so a rebuild can tell identical chunks apart
/// without keeping a second copy.
pub(super) fn text_hash(text: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// The model the stored vectors belong to, if any.
pub(super) fn stored_model(conn: &Connection) -> Result<Option<(String, usize)>> {
    let row: Option<(String, i64)> = conn
        .query_row(
            "SELECT model, dimension FROM embedding_state LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(row.map(|(model, dimension)| (model, dimension.max(0) as usize)))
}

/// Point the index at `model`. A different model deletes every stored chunk:
/// vectors from two models cannot be compared.
pub(super) fn ensure_model(conn: &mut Connection, model: &str, dimension: usize) -> Result<()> {
    if stored_model(conn)?.is_some_and(|(stored, dim)| stored == model && dim == dimension) {
        return Ok(());
    }
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM page_chunks", [])?;
    tx.execute("DELETE FROM page_embeddings", [])?;
    tx.execute("DELETE FROM embedding_state", [])?;
    tx.execute(
        "INSERT INTO embedding_state (model, dimension, built_at) VALUES (?1, ?2, ?3)",
        params![model, dimension as i64, crate::door::now_ms()],
    )?;
    tx.commit()?;
    Ok(())
}

/// Drop the whole index, keeping the model registration. The next refresh
/// embeds every live page again.
pub(super) fn clear_index(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM page_chunks", [])?;
    conn.execute("DELETE FROM page_embeddings", [])?;
    Ok(())
}

/// Trashed and purged pages leave the index. Cheap and idempotent; run it at
/// the start of every batch, so a page deleted while indexing never survives.
pub(super) fn remove_deleted_pages(conn: &Connection) -> Result<()> {
    for table in ["page_chunks", "page_embeddings"] {
        conn.execute(
            &format!(
                "DELETE FROM {table} WHERE page_id IN
                 (SELECT id FROM pages WHERE deleted_at IS NOT NULL)"
            ),
            [],
        )?;
    }
    Ok(())
}

/// Live pages whose vectors are missing or out of date, oldest change first.
pub(super) fn stale_pages(
    conn: &Connection,
    model: &str,
    limit: usize,
) -> Result<Vec<(String, i64)>> {
    let mut stmt = conn.prepare(
        "SELECT p.id, p.updated_at FROM pages p
         LEFT JOIN page_embeddings e ON e.page_id = p.id
         WHERE p.deleted_at IS NULL
           AND (e.page_id IS NULL OR e.indexed_at <> p.updated_at OR e.model <> ?1)
         ORDER BY p.updated_at, p.id
         LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![model, limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// One indexed chunk, as stored.
pub(super) struct StoredChunk {
    pub page_id: String,
    pub text: String,
    pub vector: Vec<f32>,
}

/// Every chunk in the index, with its page id. The caller filters by
/// visibility before ranking; the table is small at vault sizes.
pub(super) fn all_chunks(conn: &Connection, dimension: usize) -> Result<Vec<StoredChunk>> {
    let mut stmt = conn.prepare(
        "SELECT c.page_id, c.text, c.vector FROM page_chunks c
         JOIN pages p ON p.id = c.page_id
         WHERE p.deleted_at IS NULL",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Vec<u8>>(2)?,
        ))
    })?;
    let mut chunks = Vec::new();
    for row in rows {
        let (page_id, text, blob) = row?;
        chunks.push(StoredChunk {
            page_id,
            text,
            vector: blob_to_vector(&blob, dimension)?,
        });
    }
    Ok(chunks)
}

/// What the settings screen shows: how much of the vault is embedded and how
/// much space the vectors take.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Counts {
    pub total_pages: usize,
    pub indexed_pages: usize,
    pub chunks: usize,
    pub vector_bytes: u64,
}

pub(super) fn counts(conn: &Connection, model: &str) -> Result<Counts> {
    let total_pages: i64 = conn.query_row(
        "SELECT count(*) FROM pages WHERE deleted_at IS NULL",
        [],
        |r| r.get(0),
    )?;
    let indexed_pages: i64 = conn.query_row(
        "SELECT count(*) FROM page_embeddings e JOIN pages p ON p.id = e.page_id
         WHERE p.deleted_at IS NULL AND e.model = ?1 AND e.indexed_at = p.updated_at",
        [model],
        |r| r.get(0),
    )?;
    let (chunks, vector_bytes): (i64, i64) = conn.query_row(
        "SELECT count(*), COALESCE(SUM(LENGTH(c.vector)), 0)
         FROM page_chunks c JOIN pages p ON p.id = c.page_id
         WHERE p.deleted_at IS NULL",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(Counts {
        total_pages: total_pages.max(0) as usize,
        indexed_pages: indexed_pages.max(0) as usize,
        chunks: chunks.max(0) as usize,
        vector_bytes: vector_bytes.max(0) as u64,
    })
}
