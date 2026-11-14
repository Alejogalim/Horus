//! The embedder: one trait, a real local model, and a deterministic fake.
//!
//! The real model runs inside Horus (ONNX, no daemon and no network at query
//! time). It is loaded only after the owner explicitly downloads it; tests,
//! CI and the refresh path never fetch anything, because they use
//! [`FakeEmbedder`] or an already-downloaded model.

use std::path::Path;

use fastembed::{EmbeddingModel, TextEmbedding, TextInitOptions};

use crate::{Error, Result};

/// What every embedder must do. Tests and the desktop app use different
/// implementations behind this one interface.
pub trait Embedder: Send {
    /// Stable id of the model. A different id makes the stored vectors stale
    /// and rebuilds the whole index.
    fn model_id(&self) -> &str;

    /// Length of every vector this model returns.
    fn dimension(&self) -> usize;

    /// Embed a batch of texts, in order. Vectors are L2-normalised, so a dot
    /// product is the cosine similarity.
    fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>>;
}

/// The model Horus ships with: BAAI's bge-small-en-v1.5, 384 dimensions.
pub const MODEL_ID: &str = "bge-small-en-v1.5";
pub const MODEL_DIM: usize = 384;
/// Size of the download shown to the owner before they click (bytes).
pub const MODEL_BYTES: u64 = 133_093_490;
/// Below this, the model is still downloading or incomplete, so it must not be
/// loaded or called ready. The main weights are the last large file; the small
/// tokenizer files add a little more.
pub const MODEL_READY_BYTES: u64 = MODEL_BYTES;

/// The real embedder, running in this process through ONNX Runtime.
pub struct FastEmbedder {
    model: TextEmbedding,
    id: &'static str,
    dimension: usize,
}

impl FastEmbedder {
    /// Load the model from `cache_dir`, downloading it if it is not there yet.
    /// Call this only from an explicit "download" action: it can use the
    /// network the first time.
    pub fn load(cache_dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(cache_dir)?;
        let options = TextInitOptions::new(EmbeddingModel::BGESmallENV15)
            .with_cache_dir(cache_dir.to_path_buf())
            .with_show_download_progress(false);
        let model = TextEmbedding::try_new(options)
            .map_err(|e| Error::Embedding(format!("the local model could not be loaded: {e}")))?;
        Ok(Self {
            model,
            id: MODEL_ID,
            dimension: MODEL_DIM,
        })
    }
}

impl Embedder for FastEmbedder {
    fn model_id(&self) -> &str {
        self.id
    }

    fn dimension(&self) -> usize {
        self.dimension
    }

    fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let vectors = self
            .model
            .embed(texts, Some(8))
            .map_err(|e| Error::Embedding(format!("the local model could not embed text: {e}")))?;
        Ok(vectors.into_iter().map(normalise).collect())
    }
}

/// Total size of the model folder, so the settings screen can say what is on
/// disk and whether a download has finished.
pub fn model_folder_bytes(dir: &Path) -> u64 {
    fn walk(dir: &Path, total: &mut u64) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                walk(&entry.path(), total);
            } else if let Ok(meta) = entry.metadata() {
                *total += meta.len();
            }
        }
    }
    let mut total = 0;
    walk(dir, &mut total);
    total
}

/// A deterministic embedder for tests and for a vault whose model has not been
/// downloaded. It is a bag of words hashed into 384 dimensions: not semantic,
/// but it ranks shared words, is stable across runs and needs no network.
pub struct FakeEmbedder {
    id: &'static str,
    dimension: usize,
}

impl FakeEmbedder {
    pub fn new() -> Self {
        Self {
            id: "fake-v1",
            dimension: MODEL_DIM,
        }
    }
}

impl Default for FakeEmbedder {
    fn default() -> Self {
        Self::new()
    }
}

impl Embedder for FakeEmbedder {
    fn model_id(&self) -> &str {
        self.id
    }

    fn dimension(&self) -> usize {
        self.dimension
    }

    fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        Ok(texts
            .iter()
            .map(|text| {
                let mut vector = vec![0.0f32; self.dimension];
                for word in words(text) {
                    let hash = fnv1a(word.as_bytes());
                    let index = (hash % self.dimension as u64) as usize;
                    // A stable sign so unrelated words cancel instead of adding.
                    let sign = if hash & (1 << 63) == 0 { 1.0 } else { -1.0 };
                    vector[index] += sign;
                }
                normalise(vector)
            })
            .collect())
    }
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| word.to_lowercase())
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// L2-normalise a vector. A zero vector stays zero.
pub fn normalise(mut vector: Vec<f32>) -> Vec<f32> {
    let norm = vector.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > f32::EPSILON {
        for value in &mut vector {
            *value /= norm;
        }
    }
    vector
}

#[cfg(test)]
mod tests {
    use super::*;

    fn embed(model: &mut dyn Embedder, text: &str) -> Vec<f32> {
        model.embed(&[text.to_owned()]).unwrap().remove(0)
    }

    fn cosine(a: &[f32], b: &[f32]) -> f32 {
        a.iter().zip(b).map(|(a, b)| a * b).sum()
    }

    #[test]
    fn the_fake_embedder_is_deterministic_and_normalised() {
        let mut one = FakeEmbedder::new();
        let mut two = FakeEmbedder::new();
        let a = embed(&mut one, "The colorimeter measured absorbance");
        let b = embed(&mut two, "The colorimeter measured absorbance");
        assert_eq!(a, b);
        assert_eq!(a.len(), MODEL_DIM);
        assert!((cosine(&a, &a) - 1.0).abs() < 1e-5);

        // Case and punctuation do not change the vector.
        assert_eq!(a, embed(&mut one, "the COLORIMETER measured absorbance!"));
        let unrelated = embed(&mut one, "Parliamentary procedure");
        assert!(cosine(&a, &unrelated).abs() < 0.2);
    }

    #[test]
    fn the_fake_embedder_ranks_shared_words_higher() {
        let mut model = FakeEmbedder::new();
        let query = embed(&mut model, "photograph of a cat");
        let cat = embed(&mut model, "a cat sitting on the mat");
        let engineering = embed(&mut model, "structural engineering of bridges");
        assert!(cosine(&query, &cat) > cosine(&query, &engineering));
    }

    #[test]
    fn a_model_folder_reports_its_size() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(model_folder_bytes(dir.path()), 0);
        std::fs::write(dir.path().join("a"), b"12345").unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("sub").join("b"), b"123").unwrap();
        assert_eq!(model_folder_bytes(dir.path()), 8);
    }
}
