//! Search by meaning.
//!
//! Pages are split into chunks, embedded locally, and the vectors are kept in
//! the encrypted vault (see [`store`]). Nothing leaves the machine and no
//! vector file exists outside the database.
//!
//! The model is downloaded only when the owner clicks "Download" in the vault
//! settings, and that fetch runs outside the vault lock. [`Workspace::prepare_embedder`]
//! merely loads a model that is already on disk. Tests use [`FakeEmbedder`], so
//! no test or CI run needs the network or a real model.

mod changes;
mod chunk;
mod embedder;
mod refresh;
mod search;
mod store;

use std::path::{Path, PathBuf};

pub(crate) use changes::record as record_change;
pub use changes::{
    Change, ChangeKind, ChangePage, CURSOR_PREFIX, DEFAULT_PAGE as DEFAULT_CHANGE_PAGE,
    MAX_PAGE as MAX_CHANGE_PAGE,
};
pub use chunk::{approx_tokens, chunk_text, Chunk};
pub use embedder::{
    model_folder_bytes, Embedder, FakeEmbedder, FastEmbedder, MODEL_BYTES, MODEL_DIM, MODEL_ID,
    MODEL_READY_BYTES,
};
pub use refresh::EMBED_BATCH;
pub use search::{DEFAULT_SEMANTIC_RESULTS, MAX_SEMANTIC_RESULTS};

use crate::domain::{PageSummary, Workspace};
use crate::Result;

/// Longest snippet returned for one chunk. The chunk itself can be ~2,000
/// characters; the UI does not need all of it.
pub const SNIPPET_CHARS: usize = 400;

/// One page found by meaning, with its closest chunk and similarity. Scores
/// are cosine similarity in `[-1, 1]`, best first.
#[derive(Debug, Clone, PartialEq)]
pub struct SemanticHit {
    pub page: PageSummary,
    pub snippet: String,
    pub score: f32,
}

/// What the settings screen shows about the local model and the index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticStatus {
    /// The model currently in use, or the one that would be used.
    pub model: String,
    /// Size of the model download, shown before it is fetched.
    pub model_bytes: u64,
    /// Whether the model is on disk.
    pub downloaded: bool,
    /// Whether it is loaded in this session (semantic search can run now).
    pub ready: bool,
    /// Bytes the model currently occupies on disk. Rises during a download,
    /// which is what the settings screen shows as progress.
    pub disk_bytes: u64,
    pub total_pages: usize,
    pub indexed_pages: usize,
    pub pending_pages: usize,
    pub chunks: usize,
    /// Bytes the vectors occupy inside the vault.
    pub vector_bytes: u64,
}

/// Where the model lives for a data folder. This is the one path a download
/// needs, so it can run without the vault open or its lock held.
pub fn model_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("models")
}

impl Workspace {
    /// The folder beside the vault where the model is kept.
    pub fn model_dir(&self) -> &Path {
        &self.model_dir
    }

    /// Use `embedder` for this session. Tests pass [`FakeEmbedder`]; the app
    /// passes the real one after the owner has downloaded it.
    pub fn set_embedder(&mut self, embedder: Box<dyn Embedder>) {
        self.embedder = Some(embedder);
    }

    pub fn embedder_ready(&self) -> bool {
        self.embedder.is_some()
    }

    /// Load a model that is already on disk. A missing model is simply
    /// reported as not ready: downloading needs the models folder alone and
    /// happens outside the vault lock, in the desktop layer. This method never
    /// fetches anything.
    pub fn prepare_embedder(&mut self) -> Result<bool> {
        if self.embedder.is_some() {
            return Ok(true);
        }
        let dir = self.model_dir.clone();
        if model_folder_bytes(&dir) < MODEL_READY_BYTES {
            return Ok(false);
        }
        let embedder = FastEmbedder::load(&dir)?;
        self.embedder = Some(Box::new(embedder));
        Ok(true)
    }

    /// Forget every vector; the next refresh rebuilds from the pages.
    pub fn clear_embeddings(&mut self) -> Result<()> {
        store::clear_index(self.store.conn())
    }

    /// The model, how much of the vault is indexed and how large the index is.
    pub fn semantic_status(&self) -> Result<SemanticStatus> {
        let (model, dimension) = match &self.embedder {
            Some(embedder) => (embedder.model_id().to_owned(), embedder.dimension()),
            None => (MODEL_ID.to_owned(), MODEL_DIM),
        };
        let stored = store::stored_model(self.store.conn())?;
        let matches = stored.as_ref().is_some_and(|(stored_model, stored_dim)| {
            stored_model == &model && *stored_dim == dimension
        });
        let counts = store::counts(self.store.conn(), &model)?;
        let indexed_pages = if matches { counts.indexed_pages } else { 0 };
        let disk_bytes = model_folder_bytes(&self.model_dir);
        Ok(SemanticStatus {
            model,
            model_bytes: MODEL_BYTES,
            downloaded: self.embedder.is_some() || disk_bytes >= MODEL_READY_BYTES,
            ready: self.embedder.is_some(),
            disk_bytes,
            total_pages: counts.total_pages,
            indexed_pages,
            pending_pages: counts.total_pages.saturating_sub(indexed_pages),
            chunks: if matches { counts.chunks } else { 0 },
            vector_bytes: if matches { counts.vector_bytes } else { 0 },
        })
    }

    /// Pages changed after `since`, one entry per page, oldest first. The door
    /// filters these through visibility; this layer does not know about apps.
    pub fn changes_since(&self, since: Option<&str>, limit: usize) -> Result<ChangePage> {
        changes::changes_since(self.store.conn(), since, limit)
    }
}

/// The helpers the document index shares with the page index. Vectors and
/// hashes must use one format, so both sources go through these.
pub(crate) fn document_text_hash(text: &str) -> String {
    store::text_hash(text)
}

pub(crate) fn document_vector_to_blob(vector: &[f32]) -> Vec<u8> {
    store::vector_to_blob(vector)
}

pub(crate) fn document_blob_to_vector(bytes: &[u8], dimension: usize) -> Result<Vec<f32>> {
    store::blob_to_vector(bytes, dimension)
}

pub(crate) fn document_cosine(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

/// A short, single-paragraph preview of a chunk.
pub(crate) fn make_snippet(text: &str) -> String {
    snippet(text)
}

/// A short, single-paragraph preview of a chunk.
pub(super) fn snippet(text: &str) -> String {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
    // Chunks are Markdown so headings can start them; a snippet is prose.
    let clean = clean.trim_start_matches(|c: char| c == '#' || c.is_whitespace());
    if clean.chars().count() <= SNIPPET_CHARS {
        return clean.to_owned();
    }
    let cut: String = clean.chars().take(SNIPPET_CHARS).collect();
    let cut = match cut.rfind(char::is_whitespace) {
        Some(at) => cut[..at].trim_end().to_owned(),
        None => cut,
    };
    format!("{cut}…")
}

#[cfg(test)]
mod tests {
    use super::*;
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

    fn write(ws: &mut Workspace, page: uuid::Uuid, text: &str) {
        let doc = Doc::new();
        let fragment = doc.get_or_insert_xml_fragment("default");
        {
            let mut txn = doc.transact_mut();
            let paragraph = fragment.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
            paragraph.push_back(&mut txn, XmlTextPrelim::new(text));
        }
        let update = doc
            .transact()
            .encode_state_as_update_v1(&yrs::StateVector::default());
        ws.append_update(page, &update).unwrap();
    }

    #[test]
    fn the_feed_pages_through_changes_and_resumes_from_its_cursor() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let first = ws.create_page("First", None, None).unwrap();
        let second = ws.create_page("Second", None, None).unwrap();
        write(&mut ws, first.id, "one");
        ws.rename_page(second.id, "Renamed").unwrap();

        let page = ws.changes_since(None, 1).unwrap();
        assert_eq!(page.changes.len(), 1);
        assert!(page.has_more, "more pages were changed after this one");
        assert_eq!(page.changes[0].page_id, first.id);
        assert_eq!(page.changes[0].kind, ChangeKind::Updated);
        assert_eq!(page.next_cursor, format!("{CURSOR_PREFIX}3"));

        let rest = ws.changes_since(Some(&page.next_cursor), 10).unwrap();
        assert!(!rest.has_more);
        assert_eq!(rest.changes.len(), 1);
        assert_eq!(rest.changes[0].page_id, second.id);
        assert_eq!(rest.changes[0].kind, ChangeKind::Updated);

        // A cursor at the end answers no rows and does not move.
        let end = ws.changes_since(Some(&rest.next_cursor), 10).unwrap();
        assert!(end.changes.is_empty());
        assert_eq!(end.next_cursor, rest.next_cursor);
        assert!(!end.has_more);

        // One entry per page: the rename replaces the earlier created row in
        // the same window.
        let all = ws.changes_since(None, 50).unwrap();
        assert_eq!(
            all.changes
                .iter()
                .filter(|c| c.page_id == second.id)
                .count(),
            1
        );
    }

    #[test]
    fn trash_purge_and_private_are_recorded() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let page = ws.create_page("Page", None, None).unwrap();
        let child = ws.create_page("Child", None, Some(page.id)).unwrap();

        ws.set_page_private(page.id, true).unwrap();
        let changes = ws.changes_since(None, 50).unwrap().changes;
        // The private mark covers the page and the subpage that inherits it.
        for id in [page.id, child.id] {
            assert!(changes
                .iter()
                .any(|c| c.page_id == id && c.kind == ChangeKind::Private));
        }

        ws.trash_page(page.id).unwrap();
        let changes = ws.changes_since(None, 50).unwrap().changes;
        for id in [page.id, child.id] {
            assert!(changes
                .iter()
                .any(|c| c.page_id == id && c.kind == ChangeKind::Trashed));
        }

        ws.purge_page(page.id).unwrap();
        let changes = ws.changes_since(None, 50).unwrap().changes;
        assert!(changes
            .iter()
            .any(|c| c.page_id == page.id && c.kind == ChangeKind::Deleted));
    }

    #[test]
    fn snippets_are_one_line_and_capped() {
        assert_eq!(snippet("  a   cat\non the mat "), "a cat on the mat");
        assert_eq!(
            snippet("# Chemistry IA\n\nThe colorimeter"),
            "Chemistry IA The colorimeter"
        );
        let long = "word ".repeat(200);
        let short = snippet(&long);
        assert!(short.chars().count() <= SNIPPET_CHARS + 1);
        assert!(short.ends_with('…'));
    }

    #[test]
    fn a_bad_cursor_is_invalid_input() {
        let dir = tempfile::tempdir().unwrap();
        let ws = workspace(dir.path());
        assert!(matches!(
            ws.changes_since(Some("yesterday"), 10),
            Err(crate::Error::InvalidInput(_))
        ));
    }
}
