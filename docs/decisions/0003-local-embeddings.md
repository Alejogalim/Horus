# 0003: Embeddings computed locally, inside Horus

Date: 14 November 2026. Status: accepted. Decided by the Feature 1E builder from
the spike described below (slice 1.18). This resolves the first open item in
[0002](0002-horus-as-life-database.md): which local embedding model, and whether
it runs inside Horus or through a local runner.

## What has to stay true

- Page text and vectors never leave the machine. A model download is the only
  network use, and it happens only on the owner's explicit click, with the size
  shown first.
- Vectors are as sensitive as the text: they live inside the SQLCipher vault,
  never in a file beside it.
- Tests and CI use a deterministic fake embedder. They never fetch a model.
- The feature must not make Horus depend on another program being installed.

## Options measured

| Option | Model on disk | Added to the binary | Cold start | ~500-token chunks/s | One 500-token chunk | Memory after load / peak | Extra runtime |
|---|---:|---:|---:|---:|---:|---:|---|
| **In-process ONNX** (`fastembed` 7.7, `ort`, bge-small-en-v1.5) | 127 MB | 31.7 MB (stripped; runtime linked in) | 0.5 s warm, 2–4.5 s cold | 14.5 | 62 ms | 213 MB / 483 MB (batch of 8) | none |
| In-process candle (fastembed `bert-text`, same bge weights) | 127 MB | 9.6 MB (stripped) | 3.8 s | 3.8 (batch of 8) | 267 ms | 152 MB / 198 MB | none |
| Ollama over localhost (`nomic-embed-text`, 768 dims) | 262 MB | 0 in Horus; ~120 MB installed separately (43 MB binary + 77 MB CPU libs) | 0.27 s (cached) | 3.0 | 318 ms | 345 MB / 371 MB (the runner, plus 55 MB idle daemon) | a daemon on a localhost port, and its own model store |

Measured on this laptop: Intel Core i7-13620H, 16 threads, 15 GB RAM, Linux,
release builds, model already on disk. Throughput is for realistic page prose
(~530 tokens per chunk; batch 8 for the in-process runs, one 32-input request
for Ollama). The ONNX warm number is the second load with the file in the page
cache; the first load was 2–4.5 s. The candle run used the same chunk shape and
batch. Ollama was measured from an isolated install under `/tmp`, with
`OLLAMA_MODELS` under `/tmp` too, so the owner's own Ollama store was untouched.
Its 768 dimensions also double the vector bytes per chunk.

Brute-force cosine over 10,000 stored 384-dimension vectors takes **2 ms** in
memory (15 MB of vectors), so no approximate index is justified. Loading those
vectors from SQLite is the larger cost and is still tens of milliseconds.

## Decision

**Run bge-small-en-v1.5 in this process with ONNX Runtime** (`fastembed`, model
`BGESmallENV15`, 384 dimensions, ~127 MB download).

Why:

- It is the fastest option by ~5× at the chunk size Horus actually uses, and
  costs less memory than the batch-16 spike (the indexer embeds 8 chunks at a
  time). Ollama is slower and needs more than twice the vector space per chunk.
- There is no daemon to install, start, version or secure. Horus works with
  semantic search simply off when the model has not been downloaded.
- The binary grows by ~32 MB and the model lives beside the vault; both are
  paid once. Candle's smaller binary is not worth a 4× slower first index.
- Everything is local. `fastembed` talks to Hugging Face only when the owner
  clicks Download; after that, embedding is CPU work in this process.

The candle backend stays a viable fallback if shipping ONNX Runtime ever
becomes a problem: the `Embedder` trait isolates it to one implementation.

## How Horus uses it

- **Where:** `<data folder>/models`, next to `vault.db`. The settings screen
  shows the 127 MB size before any download and the model folder's size after.
- **When:** the model is loaded after unlock only if it is already on disk.
  Downloading requires the explicit button in the vault panel.
- **Chunking:** Markdown is split at headings and blank lines into ~400-token
  chunks (4 characters ≈ 1 token) with a 60-token overlap. Headings start a
  fresh chunk. Entry text will be added in `page_sources` when collections
  arrive; entries are pages, so their body is already indexed.
- **Storage:** chunk text, its SHA-256, and the f32 vector as a little-endian
  blob, all in the vault's encrypted tables (`0008_embeddings.sql`).
- **Refresh:** batched like the full-text index — 8 stale pages per call, one
  transaction per batch, the vault lock released between calls. Trashed and
  purged pages leave the index on the next batch.
- **Model change:** `embedding_state` holds one model id; a different id wipes
  every chunk and rebuilds, so vectors from two models are never compared.
- **Search:** cosine over the stored vectors, filtered by visibility *before*
  the ranking cut-off. At 10k chunks this is milliseconds.

## Costs and limits

- The `ort-sys` build script downloads the ONNX Runtime binaries once per build
  environment and links them into the binary. That is a build dependency, not
  vault data or a model; tests never initialize the model and never use the
  network.
- The model understands English well and other languages poorly. A multilingual
  model can replace it through the same trait; the rebuild is automatic.
- Embeddings are derived data. They are rebuilt per device, never synced, and
  are deleted with the vault.
