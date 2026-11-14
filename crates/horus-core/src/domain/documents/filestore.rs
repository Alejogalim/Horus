//! The encrypted file store: one blob per document version.
//!
//! Bytes are encrypted in 1 MiB chunks with XChaCha20-Poly1305 under a random
//! per-file key that is itself wrapped by the vault's file key. Every chunk's
//! associated data binds the document id, the version id, the chunk index and
//! whether it is the last chunk, so reordering, truncation, and swapping chunks
//! between files all fail loudly instead of yielding a plausible file.
//!
//! Everything streams: a file is read and written one chunk at a time, so a
//! 100 MB document never sits in memory whole. The one exception is text
//! extraction, which the formats themselves make random-access; it is capped.

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::vault::FilesKey;
use crate::{Error, Result};

/// Plaintext bytes in one chunk.
pub const CHUNK_BYTES: usize = 1024 * 1024;
/// The largest document Horus stores. A bigger file is refused with a clear
/// message before anything is written.
pub const MAX_DOCUMENT_BYTES: u64 = 100 * 1024 * 1024;
/// Folder inside the data directory that holds the blobs.
pub const FILES_DIR: &str = "files";

const MAGIC: &[u8; 8] = b"HORUSF01";
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;
const KEY_LEN: usize = 32;
const WRAPPED_KEY_LEN: usize = KEY_LEN + TAG_LEN;
const LENGTH_LEN: usize = 4;
/// Ciphertext of a full chunk, the largest record accepted.
const MAX_RECORD_BYTES: usize = CHUNK_BYTES + TAG_LEN;
const KEY_AAD_DOMAIN: &[u8] = b"horus/documents/file-key/v1";
const CHUNK_AAD_DOMAIN: &[u8] = b"horus/documents/chunk/v1";

/// What one written or read blob holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredFile {
    pub size: u64,
    /// Lower-case hex SHA-256 of the plaintext.
    pub sha256: String,
}

/// The store's view of one version's blob, without the document metadata.
pub struct BlobStore<'a> {
    root: PathBuf,
    wrap_key: &'a FilesKey,
}

impl<'a> BlobStore<'a> {
    pub fn new(root: &Path, wrap_key: &'a FilesKey) -> Self {
        Self {
            root: root.to_owned(),
            wrap_key,
        }
    }

    /// The blob for one version. Sharded by the first byte of the id so a
    /// large store does not put every file in one directory.
    pub fn path(&self, version: Uuid) -> PathBuf {
        let simple = version.simple().to_string();
        self.root.join(&simple[..2]).join(format!("{simple}.hrs"))
    }

    /// Encrypt `reader` into a new blob for `document`/`version`, streaming one
    /// chunk at a time. A failed write leaves no blob behind.
    pub fn write(&self, document: Uuid, version: Uuid, reader: impl Read) -> Result<StoredFile> {
        self.write_limited(document, version, reader, MAX_DOCUMENT_BYTES)
    }

    /// [`write`](Self::write) with an explicit size cap, which the importer
    /// passes after checking the source's declared length.
    pub fn write_limited(
        &self,
        document: Uuid,
        version: Uuid,
        reader: impl Read,
        limit: u64,
    ) -> Result<StoredFile> {
        let path = self.path(version);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let partial = path.with_extension("partial");
        let _ = fs::remove_file(&partial);
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&partial)?;
        let result = self.write_into(document, version, reader, limit, BufWriter::new(file));
        match result {
            Ok(stored) => {
                fs::rename(&partial, &path)?;
                Ok(stored)
            }
            Err(error) => {
                let _ = fs::remove_file(&partial);
                Err(error)
            }
        }
    }

    fn write_into(
        &self,
        document: Uuid,
        version: Uuid,
        reader: impl Read,
        limit: u64,
        mut out: BufWriter<File>,
    ) -> Result<StoredFile> {
        let mut file_key = Zeroizing::new([0u8; KEY_LEN]);
        rand::fill(&mut file_key[..]);
        let key = XChaCha20Poly1305::new_from_slice(&file_key[..])
            .map_err(|_| Error::Crypto("invalid file key length"))?;

        // Header: magic, then the file key wrapped by the vault's file key.
        out.write_all(MAGIC)?;
        let mut key_nonce = [0u8; NONCE_LEN];
        rand::fill(&mut key_nonce[..]);
        let wrapper = XChaCha20Poly1305::new_from_slice(self.wrap_key.expose())
            .map_err(|_| Error::Crypto("invalid files key length"))?;
        let wrapped = wrapper
            .encrypt(
                &XNonce::from(key_nonce),
                Payload {
                    msg: &file_key[..],
                    aad: &key_aad(document, version),
                },
            )
            .map_err(|_| Error::Crypto("failed to wrap a document key"))?;
        out.write_all(&key_nonce)?;
        out.write_all(&wrapped)?;

        let mut reader = BufReader::new(reader);
        let mut buffer = vec![0u8; CHUNK_BYTES];
        let mut total: u64 = 0;
        let mut hasher = Sha256::new();
        let mut index: u64 = 0;
        loop {
            let read = read_up_to(&mut reader, &mut buffer)?;
            if read == 0 {
                break;
            }
            total = total.saturating_add(read as u64);
            if total > limit {
                return Err(Error::Document(format!(
                    "that file is larger than {} MB",
                    limit / (1024 * 1024)
                )));
            }
            hasher.update(&buffer[..read]);
            let last = read < buffer.len() || reader.fill_buf()?.is_empty();
            let mut nonce = [0u8; NONCE_LEN];
            rand::fill(&mut nonce[..]);
            let ciphertext = key
                .encrypt(
                    &XNonce::from(nonce),
                    Payload {
                        msg: &buffer[..read],
                        aad: &chunk_aad(document, version, index, last),
                    },
                )
                .map_err(|_| Error::Crypto("failed to encrypt a document chunk"))?;
            out.write_all(&nonce)?;
            out.write_all(&(ciphertext.len() as u32).to_le_bytes())?;
            out.write_all(&ciphertext)?;
            index += 1;
            if last {
                break;
            }
        }
        out.flush()?;
        let out = out
            .into_inner()
            .map_err(|_| Error::Crypto("flush failed"))?;
        out.sync_all()?;
        Ok(StoredFile {
            size: total,
            sha256: hex(hasher.finalize()),
        })
    }

    /// Decrypt one blob into `writer`, one chunk at a time. Returns the number
    /// of plaintext bytes written. Any tampering, truncation or reordering is
    /// reported as damage, never as a shorter file.
    pub fn read_into(&self, document: Uuid, version: Uuid, mut writer: impl Write) -> Result<u64> {
        let path = self.path(version);
        let mut file = BufReader::new(File::open(&path)?);
        let mut magic = [0u8; 8];
        file.read_exact(&mut magic).map_err(|_| damaged())?;
        if &magic != MAGIC {
            return Err(damaged());
        }
        let mut key_nonce = [0u8; NONCE_LEN];
        file.read_exact(&mut key_nonce).map_err(|_| damaged())?;
        let mut wrapped = [0u8; WRAPPED_KEY_LEN];
        file.read_exact(&mut wrapped).map_err(|_| damaged())?;
        let file_key = Zeroizing::new(
            XChaCha20Poly1305::new_from_slice(self.wrap_key.expose())
                .map_err(|_| Error::Crypto("invalid files key length"))?
                .decrypt(
                    &XNonce::from(key_nonce),
                    Payload {
                        msg: &wrapped,
                        aad: &key_aad(document, version),
                    },
                )
                .map_err(|_| damaged())?,
        );
        if file_key.len() != KEY_LEN {
            return Err(damaged());
        }
        let key = XChaCha20Poly1305::new_from_slice(&file_key[..])
            .map_err(|_| Error::Crypto("invalid file key length"))?;

        let mut total: u64 = 0;
        let mut index: u64 = 0;
        loop {
            let mut nonce = [0u8; NONCE_LEN];
            match file.read_exact(&mut nonce) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(e.into()),
            }
            let mut length = [0u8; LENGTH_LEN];
            file.read_exact(&mut length).map_err(|_| damaged())?;
            let length = u32::from_le_bytes(length) as usize;
            if length == 0 || length > MAX_RECORD_BYTES {
                return Err(damaged());
            }
            let mut ciphertext = vec![0u8; length];
            file.read_exact(&mut ciphertext).map_err(|_| damaged())?;
            let last = file.fill_buf()?.is_empty();
            // A chunk that is not the last one must be a full chunk: a short
            // record in the middle means bytes were cut out.
            if !last && length != MAX_RECORD_BYTES {
                return Err(damaged());
            }
            let plain = key
                .decrypt(
                    &XNonce::from(nonce),
                    Payload {
                        msg: &ciphertext,
                        aad: &chunk_aad(document, version, index, last),
                    },
                )
                .map_err(|_| damaged())?;
            total = total.saturating_add(plain.len() as u64);
            writer.write_all(&plain)?;
            index += 1;
            if last {
                break;
            }
        }
        writer.flush()?;
        Ok(total)
    }

    /// A reader over one version's plaintext, decrypting one chunk at a time.
    /// Used when a version is restored or re-exported without a temp file.
    pub fn stream(&self, document: Uuid, version: Uuid) -> Result<BlobStream> {
        BlobStream::open(self, document, version)
    }

    /// Read a whole version, for a preview or a conversion. Capped at
    /// [`MAX_DOCUMENT_BYTES`]; normal reads stream instead.
    pub fn read_all(&self, document: Uuid, version: Uuid) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        self.read_into(document, version, &mut bytes)?;
        Ok(bytes)
    }

    /// The SHA-256 of the decrypted bytes, without keeping them.
    #[cfg(test)]
    pub fn sha256(&self, document: Uuid, version: Uuid) -> Result<String> {
        struct Hasher(Sha256);
        impl Write for Hasher {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0.update(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut hasher = Hasher(Sha256::new());
        self.read_into(document, version, &mut hasher)?;
        Ok(hex(hasher.0.finalize()))
    }

    /// Remove one version's blob. Best effort: a missing blob is already gone.
    pub fn delete(&self, version: Uuid) -> Result<()> {
        match fs::remove_file(self.path(version)) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        Ok(())
    }

    /// Copy every blob under `root` into `to`, preserving the layout, for a
    /// backup. Files are copied as they are: they are already encrypted.
    pub fn copy_tree(&self, to: &Path) -> Result<u64> {
        let mut copied = 0;
        let mut stack = vec![self.root.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries {
                let entry = entry?;
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().and_then(|e| e.to_str()) != Some("hrs") {
                    continue;
                }
                let relative = path.strip_prefix(&self.root).map_err(|_| {
                    Error::InvalidInput("a file store path escaped its root".into())
                })?;
                let target = to.join(relative);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::copy(&path, &target)?;
                copied += 1;
            }
        }
        // The destination folder itself may be empty; create it anyway so a
        // backup always carries the store.
        fs::create_dir_all(to)?;
        Ok(copied)
    }
}

/// A reader that decrypts a stored version one chunk at a time. Restoring an
/// old version copies it through this, so no plaintext temp file is written.
pub struct BlobStream {
    file: BufReader<File>,
    key: XChaCha20Poly1305,
    document: Uuid,
    version: Uuid,
    index: u64,
    pending: Vec<u8>,
    offset: usize,
    done: bool,
}

impl BlobStream {
    fn open(store: &BlobStore<'_>, document: Uuid, version: Uuid) -> Result<Self> {
        let mut file = BufReader::new(File::open(store.path(version))?);
        let mut magic = [0u8; 8];
        file.read_exact(&mut magic).map_err(|_| damaged())?;
        if &magic != MAGIC {
            return Err(damaged());
        }
        let mut key_nonce = [0u8; NONCE_LEN];
        file.read_exact(&mut key_nonce).map_err(|_| damaged())?;
        let mut wrapped = [0u8; WRAPPED_KEY_LEN];
        file.read_exact(&mut wrapped).map_err(|_| damaged())?;
        let file_key = Zeroizing::new(
            XChaCha20Poly1305::new_from_slice(store.wrap_key.expose())
                .map_err(|_| Error::Crypto("invalid files key length"))?
                .decrypt(
                    &XNonce::from(key_nonce),
                    Payload {
                        msg: &wrapped,
                        aad: &key_aad(document, version),
                    },
                )
                .map_err(|_| damaged())?,
        );
        let key = XChaCha20Poly1305::new_from_slice(&file_key[..])
            .map_err(|_| Error::Crypto("invalid file key length"))?;
        Ok(Self {
            file,
            key,
            document,
            version,
            index: 0,
            pending: Vec::new(),
            offset: 0,
            done: false,
        })
    }

    /// Decrypt the next chunk into `pending`. Returns false at the end.
    fn next_chunk(&mut self) -> Result<bool> {
        if self.done {
            return Ok(false);
        }
        let mut nonce = [0u8; NONCE_LEN];
        match self.file.read_exact(&mut nonce) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                self.done = true;
                return Ok(false);
            }
            Err(e) => return Err(e.into()),
        }
        let mut length = [0u8; LENGTH_LEN];
        self.file.read_exact(&mut length).map_err(|_| damaged())?;
        let length = u32::from_le_bytes(length) as usize;
        if length == 0 || length > MAX_RECORD_BYTES {
            return Err(damaged());
        }
        let mut ciphertext = vec![0u8; length];
        self.file
            .read_exact(&mut ciphertext)
            .map_err(|_| damaged())?;
        let last = self.file.fill_buf()?.is_empty();
        if !last && length != MAX_RECORD_BYTES {
            return Err(damaged());
        }
        self.pending = self
            .key
            .decrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: &ciphertext,
                    aad: &chunk_aad(self.document, self.version, self.index, last),
                },
            )
            .map_err(|_| damaged())?;
        self.index += 1;
        self.offset = 0;
        if last {
            self.done = true;
        }
        Ok(true)
    }
}

impl Read for BlobStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        while self.offset >= self.pending.len() {
            if self.done {
                return Ok(0);
            }
            match self.next_chunk() {
                Ok(true) => {}
                Ok(false) => return Ok(0),
                Err(e) => {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        e.to_string(),
                    ))
                }
            }
        }
        let available = self.pending.len() - self.offset;
        let take = available.min(buf.len());
        buf[..take].copy_from_slice(&self.pending[self.offset..self.offset + take]);
        self.offset += take;
        Ok(take)
    }
}

/// Replace a file's bytes with zeros before unlinking it, best effort. Used
/// for the decrypted copies an external editor works on.
pub fn overwrite_then_remove(path: &Path) {
    if let Ok(size) = fs::metadata(path).map(|meta| meta.len()) {
        if let Ok(mut file) = OpenOptions::new().write(true).open(path) {
            let zeros = [0u8; 8192];
            let mut left = size;
            while left > 0 {
                let take = left.min(zeros.len() as u64) as usize;
                if file.write_all(&zeros[..take]).is_err() {
                    break;
                }
                left -= take as u64;
            }
            let _ = file.sync_all();
        }
    }
    let _ = fs::remove_file(path);
}

/// Read at most `buf.len()` bytes, filling `buf` unless the reader ends first.
fn read_up_to(reader: &mut impl Read, buf: &mut [u8]) -> Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Ok(filled)
}

fn key_aad(document: Uuid, version: Uuid) -> Vec<u8> {
    let mut aad = Vec::with_capacity(KEY_AAD_DOMAIN.len() + 32);
    aad.extend_from_slice(KEY_AAD_DOMAIN);
    aad.extend_from_slice(document.as_bytes());
    aad.extend_from_slice(version.as_bytes());
    aad
}

fn chunk_aad(document: Uuid, version: Uuid, index: u64, last: bool) -> Vec<u8> {
    let mut aad = Vec::with_capacity(CHUNK_AAD_DOMAIN.len() + 16 + 16 + 8 + 1);
    aad.extend_from_slice(CHUNK_AAD_DOMAIN);
    aad.extend_from_slice(document.as_bytes());
    aad.extend_from_slice(version.as_bytes());
    aad.extend_from_slice(&index.to_be_bytes());
    aad.push(u8::from(last));
    aad
}

fn damaged() -> Error {
    Error::Document("this document's stored bytes are damaged or were tampered with".into())
}

fn hex(bytes: impl AsRef<[u8]>) -> String {
    bytes.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::{DatabaseKey, KdfParams};
    use secrecy::SecretString;

    fn files_key() -> FilesKey {
        DatabaseKey::from_bytes([7u8; 32]).files_key().unwrap()
    }

    fn store<'a>(dir: &'a Path, key: &'a FilesKey) -> BlobStore<'a> {
        BlobStore::new(&dir.join(FILES_DIR), key)
    }

    #[test]
    fn a_round_trip_gives_back_every_byte() {
        let dir = tempfile::tempdir().unwrap();
        let key = files_key();
        let store = store(dir.path(), &key);
        let document = Uuid::now_v7();
        let version = Uuid::now_v7();
        let data = b"hello, encrypted world".repeat(1000);
        let written = store.write(document, version, &data[..]).unwrap();
        assert_eq!(written.size, data.len() as u64);
        assert_eq!(written.sha256, {
            let mut h = Sha256::new();
            h.update(&data);
            hex(h.finalize())
        });
        let read = store.read_all(document, version).unwrap();
        assert_eq!(read, data);
        assert_eq!(store.sha256(document, version).unwrap(), written.sha256);
    }

    #[test]
    fn many_chunks_and_an_empty_file_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let key = files_key();
        let store = store(dir.path(), &key);
        let document = Uuid::now_v7();
        for size in [
            0,
            1,
            CHUNK_BYTES - 1,
            CHUNK_BYTES,
            CHUNK_BYTES + 1,
            CHUNK_BYTES * 2 + 17,
        ] {
            let version = Uuid::now_v7();
            let data: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
            let written = store.write(document, version, &data[..]).unwrap();
            assert_eq!(written.size, size as u64);
            assert_eq!(store.read_all(document, version).unwrap(), data, "{size}");
        }
    }

    #[test]
    fn no_plaintext_is_written_to_disk() {
        const MARKER: &[u8] = b"PlaintextMarker-51fd-inside-a-document";
        let dir = tempfile::tempdir().unwrap();
        let key = files_key();
        let store = store(dir.path(), &key);
        let document = Uuid::now_v7();
        let version = Uuid::now_v7();
        store.write(document, version, MARKER).unwrap();
        let raw = fs::read(store.path(version)).unwrap();
        assert!(!raw.windows(MARKER.len()).any(|window| window == MARKER));
        // The correct file key opens it; a different one does not.
        assert_eq!(store.read_all(document, version).unwrap(), MARKER);
        let other = DatabaseKey::from_bytes([9u8; 32]).files_key().unwrap();
        assert!(BlobStore::new(&dir.path().join(FILES_DIR), &other)
            .read_all(document, version)
            .is_err());
    }

    /// Flip one byte of the blob at `at` from the end.
    fn flip(path: &Path, at: usize) {
        let mut bytes = fs::read(path).unwrap();
        let index = bytes.len() - at;
        bytes[index] ^= 1;
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn tampering_is_detected() {
        let dir = tempfile::tempdir().unwrap();
        let key = files_key();
        let store = store(dir.path(), &key);
        let document = Uuid::now_v7();
        let version = Uuid::now_v7();
        let data: Vec<u8> = (0..CHUNK_BYTES * 2 + 100)
            .map(|i| (i % 251) as u8)
            .collect();
        store.write(document, version, &data[..]).unwrap();
        let path = store.path(version);
        let original = fs::read(&path).unwrap();

        // A flipped ciphertext byte.
        fs::write(&path, &original).unwrap();
        flip(&path, 10);
        assert!(store.read_all(document, version).is_err(), "flipped byte");

        // A dropped last chunk: cut the blob in the middle of the third chunk.
        fs::write(&path, &original).unwrap();
        let cut = original.len() / 2;
        fs::write(&path, &original[..cut]).unwrap();
        assert!(store.read_all(document, version).is_err(), "truncated");

        // Reordered chunks: swap two equally sized chunk records.
        fs::write(&path, &original).unwrap();
        let header = MAGIC.len() + NONCE_LEN + WRAPPED_KEY_LEN;
        let record = NONCE_LEN + LENGTH_LEN + MAX_RECORD_BYTES;
        let first_end = header + record;
        let second_end = first_end + record;
        let mut swapped = Vec::new();
        swapped.extend_from_slice(&original[..header]);
        swapped.extend_from_slice(&original[first_end..second_end]);
        swapped.extend_from_slice(&original[header..first_end]);
        swapped.extend_from_slice(&original[second_end..]);
        fs::write(&path, &swapped).unwrap();
        assert!(store.read_all(document, version).is_err(), "swapped chunks");

        // Swapped with another document's blob.
        let other_document = Uuid::now_v7();
        let other_version = Uuid::now_v7();
        store
            .write(other_document, other_version, &data[..])
            .unwrap();
        let other_path = store.path(other_version);
        fs::write(&path, fs::read(&other_path).unwrap()).unwrap();
        assert!(
            store.read_all(document, version).is_err(),
            "swapped between files"
        );
        // The other file still reads.
        assert_eq!(store.read_all(other_document, other_version).unwrap(), data);
    }

    #[test]
    fn the_size_cap_is_clear_and_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let key = files_key();
        let store = store(dir.path(), &key);
        let document = Uuid::now_v7();
        let version = Uuid::now_v7();
        let too_much = vec![0u8; 4096];
        let error = store
            .write_limited(document, version, &too_much[..], 1024)
            .unwrap_err();
        assert!(matches!(error, Error::Document(_)), "{error}");
        assert!(!store.path(version).exists());
        assert!(!store.path(version).with_extension("partial").exists());
    }

    #[test]
    fn a_passphrase_change_keeps_documents_readable() {
        use crate::domain::Workspace;
        use crate::vault;

        let dir = tempfile::tempdir().unwrap();
        let pass = SecretString::from("correct horse battery".to_owned());
        let mut ws =
            Workspace::create_with_params(dir.path(), &pass, KdfParams::OWASP_MIN).unwrap();
        let document = ws
            .import_document(
                &mut std::io::Cursor::new(b"kept across a passphrase change".to_vec()),
                "kept.txt",
                None,
            )
            .unwrap();
        drop(ws);
        vault::change_passphrase(
            dir.path(),
            &pass,
            &SecretString::from("a brand new passphrase".to_owned()),
        )
        .unwrap();
        let ws = Workspace::open(
            vault::unlock(
                dir.path(),
                &SecretString::from("a brand new passphrase".to_owned()),
            )
            .unwrap(),
        )
        .unwrap();
        let mut bytes = Vec::new();
        ws.export_current(&mut bytes, document.id, None).unwrap();
        assert_eq!(bytes, b"kept across a passphrase change");
    }
}
