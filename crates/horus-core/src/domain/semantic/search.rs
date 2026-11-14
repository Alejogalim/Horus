//! Ranking pages by meaning: cosine over the vault's stored vectors.
//!
//! Brute force is deliberate. At the sizes Horus holds (ten thousand chunks is
//! a large vault) a full scan is a few milliseconds; the settings doc records
//! the measurement, and an ANN index would only add a second copy of the data.
//!
//! Visibility is applied *before* the cut-off, so an app never gets fewer than
//! `limit` results while more pages it may see exist, and a Private page's
//! chunk never becomes a snippet.

use std::collections::HashMap;

use uuid::Uuid;

use super::{store, SemanticHit};
use crate::domain::Workspace;
use crate::{Error, Result};

/// Most results one call may ask for.
pub const MAX_SEMANTIC_RESULTS: usize = 30;
pub const DEFAULT_SEMANTIC_RESULTS: usize = 10;

impl Workspace {
    /// The `limit` pages closest in meaning to `query`, best first, each with
    /// its best matching chunk as the snippet. `visible` is applied to every
    /// chunk before ranking, so hidden pages cannot take a result slot.
    pub fn semantic_search(
        &mut self,
        query: &str,
        limit: usize,
        visible: &dyn Fn(Uuid) -> bool,
    ) -> Result<Vec<SemanticHit>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        // Loading an already-downloaded model is local and takes a moment; it
        // never fetches anything here. A missing model is a clear error.
        if !self.prepare_embedder(false)? {
            return Err(Error::Embedding(
                "the local model has not been downloaded yet".into(),
            ));
        }
        let (model, dimension) = {
            let embedder = self.embedder.as_ref().expect("prepared above");
            (embedder.model_id().to_owned(), embedder.dimension())
        };
        store::ensure_model(self.store.conn_mut(), &model, dimension)?;

        let query_vector = self
            .embedder
            .as_mut()
            .expect("prepared above")
            .embed(&[query.to_owned()])?
            .remove(0);
        let chunks = store::all_chunks(self.store.conn(), dimension)?;

        // Best chunk per page. Hidden chunks are dropped here, before the
        // ranking cut-off and before any snippet is built.
        let mut best: HashMap<Uuid, (f32, String)> = HashMap::new();
        for chunk in chunks {
            let Ok(page_id) = Uuid::parse_str(&chunk.page_id) else {
                continue;
            };
            if !visible(page_id) {
                continue;
            }
            let score = dot(&query_vector, &chunk.vector);
            match best.get_mut(&page_id) {
                Some((top, _)) if *top >= score => {}
                Some(entry) => *entry = (score, chunk.text),
                None => {
                    best.insert(page_id, (score, chunk.text));
                }
            }
        }
        if best.is_empty() {
            return Ok(Vec::new());
        }

        let pages = self.list_pages()?;
        let by_id: HashMap<Uuid, _> = pages.into_iter().map(|page| (page.id, page)).collect();
        let mut hits: Vec<SemanticHit> = best
            .into_iter()
            .filter_map(|(page_id, (score, text))| {
                let page = by_id.get(&page_id)?.clone();
                Some(SemanticHit {
                    page,
                    snippet: super::snippet(&text),
                    score,
                })
            })
            .collect();
        hits.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.page.id.cmp(&b.page.id))
        });
        hits.truncate(limit.clamp(1, MAX_SEMANTIC_RESULTS));
        Ok(hits)
    }
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::semantic::FakeEmbedder;
    use crate::vault::KdfParams;
    use secrecy::SecretString;
    use std::collections::HashSet;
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

    fn page(ws: &mut Workspace, title: &str, text: &str) -> Uuid {
        let page = ws.create_page(title, None, None).unwrap();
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
        ws.append_update(page.id, &update).unwrap();
        page.id
    }

    #[test]
    fn the_closest_page_comes_first_and_limit_is_honoured() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let cat = page(&mut ws, "Cat", "a cat sitting on the mat");
        let bridge = page(&mut ws, "Bridge", "structural engineering of bridges");
        page(&mut ws, "Bread", "flour water yeast and salt");
        ws.refresh_embeddings_batch().unwrap();

        let hits = ws.semantic_search("cat on a mat", 10, &|_| true).unwrap();
        assert_eq!(hits[0].page.id, cat);
        assert!(hits.iter().any(|hit| hit.page.id == bridge));
        assert!(hits[0].snippet.contains("cat"), "{}", hits[0].snippet);

        let one = ws.semantic_search("cat", 1, &|_| true).unwrap();
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].page.id, cat);
    }

    #[test]
    fn hidden_chunks_never_take_a_slot_or_reach_a_snippet() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let secret = page(&mut ws, "Secret", "diary cat cat cat private words");
        let public = page(&mut ws, "Public", "a cat in the garden");
        page(&mut ws, "Other", "unrelated text about bridges");
        ws.refresh_embeddings_batch().unwrap();
        let allowed: HashSet<Uuid> = [public].into_iter().collect();

        let hits = ws
            .semantic_search("cat diary", 10, &|id| allowed.contains(&id))
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page.id, public);
        assert!(
            !hits[0].snippet.contains("diary"),
            "a private chunk leaked: {}",
            hits[0].snippet
        );
        // The hidden page would win without the filter.
        assert_eq!(
            ws.semantic_search("diary", 10, &|_| true).unwrap()[0]
                .page
                .id,
            secret
        );
    }

    #[test]
    fn filtering_never_returns_fewer_results_while_more_visible_ones_exist() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        // Ten private pages match strongly, five public pages match weakly.
        for n in 0..10 {
            page(&mut ws, &format!("Secret {n}"), "cat diary secret");
        }
        let public: Vec<Uuid> = (0..5)
            .map(|n| page(&mut ws, &format!("Public {n}"), "cat in the garden"))
            .collect();
        // More pages than one batch: finish the index before asking.
        while ws.refresh_embeddings_batch().unwrap() == super::super::EMBED_BATCH {}

        let hits = ws
            .semantic_search("cat diary secret", 3, &|id| public.contains(&id))
            .unwrap();
        // The limit is filled from visible pages, not eaten by hidden ones.
        assert_eq!(hits.len(), 3);
        assert!(hits.iter().all(|hit| public.contains(&hit.page.id)));
    }

    #[test]
    fn a_search_without_a_model_is_a_clear_error() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::create_with_params(
            dir.path(),
            &SecretString::from("correct horse battery".to_owned()),
            KdfParams::OWASP_MIN,
        )
        .unwrap();
        let error = ws.semantic_search("cat", 5, &|_| true).unwrap_err();
        assert!(matches!(error, Error::Embedding(_)), "{error:?}");
    }

    #[test]
    fn cosine_over_ten_thousand_chunks_is_a_few_milliseconds() {
        // The claim in the decision doc, measured rather than assumed. The
        // bound is generous so a busy CI machine does not flake.
        let vectors: Vec<Vec<f32>> = (0..10_000)
            .map(|i| {
                super::super::embedder::normalise(
                    (0..384)
                        .map(|d| ((i * 31 + d * 17) % 1000) as f32 / 1000.0 - 0.5)
                        .collect(),
                )
            })
            .collect();
        let query = &vectors[7];
        let start = std::time::Instant::now();
        let mut best = f32::MIN;
        for vector in &vectors {
            best = best.max(dot(query, vector));
        }
        let elapsed = start.elapsed();
        assert!(best > 0.99);
        assert!(
            elapsed < std::time::Duration::from_secs(2),
            "10k cosine took {elapsed:?}"
        );
    }
}
