//! Keeping the vector index in step with the pages.
//!
//! Like the full-text index, this runs in batches: a call indexes at most
//! [`EMBED_BATCH`] stale pages, committing once at the end. The desktop app
//! calls it repeatedly, releasing the vault lock between batches so a save is
//! never stuck behind a first build.

use rusqlite::params;
use uuid::Uuid;

use super::chunk::{chunk_text, Chunk};
use super::store;
use crate::domain::Workspace;
use crate::{Error, Result};

/// Stale pages one refresh call embeds. Embedding is the slow part, so the
/// batch stays small: a few seconds of work, then the database goes.
pub const EMBED_BATCH: usize = 8;

/// One page embedded and ready to write, built before the write transaction so
/// the database is not held while the model works.
struct Prepared {
    id: String,
    updated_at: i64,
    chunks: Vec<Chunk>,
    vectors: Vec<Vec<f32>>,
}

impl Workspace {
    /// Index at most [`EMBED_BATCH`] stale pages and return how many were
    /// indexed. Zero means the index is up to date (or no model is loaded, in
    /// which case there is nothing to index with).
    pub fn refresh_embeddings_batch(&mut self) -> Result<usize> {
        let Some((model, dimension)) = self
            .embedder
            .as_ref()
            .map(|e| (e.model_id().to_owned(), e.dimension()))
        else {
            return Ok(0);
        };
        store::ensure_model(self.store.conn_mut(), &model, dimension)?;
        // A trashed page must not survive in the index even if it was never
        // re-embedded, so this runs before every batch.
        store::remove_deleted_pages(self.store.conn())?;

        let stale = store::stale_pages(self.store.conn(), &model, EMBED_BATCH)?;
        let mut prepared: Vec<Prepared> = Vec::with_capacity(stale.len());
        for (id, updated_at) in &stale {
            let page_id = Uuid::parse_str(id)
                .map_err(|_| Error::Embedding("the page index holds a bad id".into()))?;
            // The one place page text is chosen. Entries are pages in the
            // collections model, so their body is already included; when entry
            // fields arrive, append their text inside `page_sources` and nothing
            // else in the embedder changes.
            let chunks: Vec<Chunk> = page_sources(self, page_id)?
                .iter()
                .flat_map(|text| chunk_text(text))
                .collect();
            let texts: Vec<String> = chunks.iter().map(|c| c.text.clone()).collect();
            let vectors = if texts.is_empty() {
                Vec::new()
            } else {
                self.embedder
                    .as_mut()
                    .expect("checked above")
                    .embed(&texts)?
            };
            if vectors.len() != chunks.len() {
                return Err(Error::Embedding(
                    "the model returned the wrong number of vectors".into(),
                ));
            }
            for vector in &vectors {
                if vector.len() != dimension {
                    return Err(Error::Embedding(
                        "the model returned a vector of the wrong size".into(),
                    ));
                }
            }
            prepared.push(Prepared {
                id: id.clone(),
                updated_at: *updated_at,
                chunks,
                vectors,
            });
        }

        let tx = self.store.conn_mut().transaction()?;
        for page in prepared {
            let Prepared {
                id,
                updated_at,
                chunks,
                vectors,
            } = page;
            tx.execute("DELETE FROM page_chunks WHERE page_id = ?1", [&id])?;
            for (position, (chunk, vector)) in chunks.iter().zip(&vectors).enumerate() {
                tx.execute(
                    "INSERT INTO page_chunks (page_id, position, text, text_hash, vector)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        id,
                        position as i64,
                        chunk.text,
                        store::text_hash(&chunk.text),
                        store::vector_to_blob(vector)
                    ],
                )?;
            }
            tx.execute(
                "INSERT INTO page_embeddings (page_id, model, indexed_at, chunk_count)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(page_id) DO UPDATE SET
                     model = excluded.model,
                     indexed_at = excluded.indexed_at,
                     chunk_count = excluded.chunk_count",
                params![id, model, updated_at, chunks.len() as i64],
            )?;
        }
        tx.commit()?;
        Ok(stale.len())
    }
}

/// The text of one page, as Markdown so headings survive and chunks can start
/// there. A page with no body still gets a row (zero chunks) so it is not
/// retried forever.
fn page_sources(ws: &Workspace, page_id: Uuid) -> Result<Vec<String>> {
    Ok(vec![ws.page_markdown(page_id, &|_| None)?])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::semantic::{Embedder, FakeEmbedder, SemanticStatus};
    use crate::vault::KdfParams;
    use secrecy::SecretString;
    use std::path::Path;
    use yrs::{Doc, ReadTxn, Transact, XmlElementPrelim, XmlFragment, XmlTextPrelim};

    fn workspace(dir: &Path) -> Workspace {
        let mut ws = Workspace::create_with_params(
            dir,
            &SecretString::from("correct horse battery".to_owned()),
            KdfParams::OWASP_MIN,
        )
        .unwrap();
        ws.set_embedder(Box::new(FakeEmbedder::new()));
        ws
    }

    fn write(ws: &mut Workspace, page: Uuid, paragraphs: &[&str]) {
        let doc = Doc::new();
        let fragment = doc.get_or_insert_xml_fragment("default");
        {
            let mut txn = doc.transact_mut();
            for text in paragraphs {
                let paragraph = fragment.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
                paragraph.push_back(&mut txn, XmlTextPrelim::new(*text));
            }
        }
        let update = doc
            .transact()
            .encode_state_as_update_v1(&yrs::StateVector::default());
        ws.append_update(page, &update).unwrap();
    }

    fn chunk_rows(ws: &Workspace) -> i64 {
        ws.store()
            .conn()
            .query_row("SELECT count(*) FROM page_chunks", [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn only_stale_pages_are_reindexed_and_batches_release_between_calls() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let mut pages = Vec::new();
        for n in 0..(EMBED_BATCH + 3) {
            let page = ws.create_page(&format!("Page {n}"), None, None).unwrap();
            write(&mut ws, page.id, &["a unique batch marker"]);
            pages.push(page.id);
        }

        assert_eq!(ws.refresh_embeddings_batch().unwrap(), EMBED_BATCH);
        assert_eq!(ws.refresh_embeddings_batch().unwrap(), 3);
        assert_eq!(ws.refresh_embeddings_batch().unwrap(), 0);
        assert_eq!(chunk_rows(&ws), pages.len() as i64);

        // A fresh page is the only one indexed next time.
        let fresh = ws.create_page("Fresh", None, None).unwrap();
        write(&mut ws, fresh.id, &["something new"]);
        assert_eq!(ws.refresh_embeddings_batch().unwrap(), 1);
        assert_eq!(ws.refresh_embeddings_batch().unwrap(), 0);

        // An edit makes only that page stale again.
        write(&mut ws, pages[0], &["edited text"]);
        assert_eq!(ws.refresh_embeddings_batch().unwrap(), 1);
        assert_eq!(chunk_rows(&ws), pages.len() as i64 + 1);
    }

    #[test]
    fn trashing_a_page_removes_its_chunks_even_before_it_is_reindexed() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let page = ws.create_page("Cat", None, None).unwrap();
        write(&mut ws, page.id, &["a cat on the mat"]);
        ws.refresh_embeddings_batch().unwrap();
        assert!(chunk_rows(&ws) > 0);

        ws.trash_page(page.id).unwrap();
        ws.refresh_embeddings_batch().unwrap();
        assert_eq!(chunk_rows(&ws), 0);
        let embeddings: i64 = ws
            .store()
            .conn()
            .query_row("SELECT count(*) FROM page_embeddings", [], |r| r.get(0))
            .unwrap();
        assert_eq!(embeddings, 0);
    }

    #[test]
    fn a_model_change_wipes_every_stored_vector() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let page = ws.create_page("Cat", None, None).unwrap();
        write(&mut ws, page.id, &["a cat on the mat"]);
        ws.refresh_embeddings_batch().unwrap();
        assert!(chunk_rows(&ws) > 0);

        // A different model id must never be compared with the stored vectors.
        struct Other;
        impl Embedder for Other {
            fn model_id(&self) -> &str {
                "other-v1"
            }
            fn dimension(&self) -> usize {
                384
            }
            fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
                Ok(texts.iter().map(|_| vec![1.0; 384]).collect())
            }
        }
        ws.set_embedder(Box::new(Other));
        ws.refresh_embeddings_batch().unwrap();
        let models: Vec<String> = ws
            .store()
            .conn()
            .prepare("SELECT model FROM page_embeddings")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(models, ["other-v1"]);
    }

    #[test]
    fn status_counts_pages_and_the_space_vectors_take() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let page = ws.create_page("Cat", None, None).unwrap();
        write(&mut ws, page.id, &["a cat on the mat"]);
        let before = ws.semantic_status().unwrap();
        assert_eq!(before.total_pages, 1);
        assert_eq!(before.indexed_pages, 0);
        assert_eq!(before.pending_pages, 1);
        assert_eq!(before.disk_bytes, 0, "the fake model is not on disk");

        ws.refresh_embeddings_batch().unwrap();
        let after: SemanticStatus = ws.semantic_status().unwrap();
        assert_eq!(after.indexed_pages, 1);
        assert_eq!(after.pending_pages, 0);
        assert!(after.chunks >= 1);
        // 384 f32s per chunk, plus nothing else in the blob.
        assert_eq!(after.vector_bytes, after.chunks as u64 * 384 * 4);
    }

    #[test]
    fn vectors_live_only_inside_the_encrypted_database() {
        const MARKER: &str = "VectorPlaintextMarker-4c1d";
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let page = ws.create_page("Cat", None, None).unwrap();
        write(&mut ws, page.id, &[&format!("{MARKER} a cat on the mat")]);
        ws.refresh_embeddings_batch().unwrap();

        let (chunks, blob_bytes): (i64, i64) = ws
            .store()
            .conn()
            .query_row(
                "SELECT count(*), COALESCE(SUM(LENGTH(vector)), 0) FROM page_chunks",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert!(chunks >= 1);
        assert_eq!(blob_bytes, chunks * 384 * 4, "f32 blobs, nothing else");

        // No vector file, and no plaintext chunk text, beside the database.
        for entry in std::fs::read_dir(dir.path()).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                continue;
            }
            let name = path.file_name().unwrap().to_string_lossy().to_lowercase();
            assert!(
                !name.ends_with(".vec") && !name.ends_with(".npy") && !name.ends_with(".bin"),
                "a vector file was written: {name}"
            );
            let bytes = std::fs::read(&path).unwrap();
            assert!(
                !bytes.windows(MARKER.len()).any(|w| w == MARKER.as_bytes()),
                "chunk text leaked into {name}"
            );
        }
    }
}
