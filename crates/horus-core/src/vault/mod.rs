//! Key hierarchy: passphrase -Argon2id-> KEK -unwraps-> DEK -HKDF-> database key.
//!
//! The plaintext header file (`header.json`) holds the format version, salt,
//! Argon2 parameters, device ID and the wrapped DEK. All of those fields are
//! bound to the wrapped DEK as associated data, so changing any of them makes
//! unlock fail.
//!
//! The header can also hold the DEK wrapped a second time, under the recovery
//! key (see [`recovery`]). Changing the passphrase or recovering re-wraps the
//! DEK only: the DEK itself, and so the database, never changes.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{Error, Result};

mod recovery;
mod strength;
pub use recovery::RecoveryKey;
pub use strength::{passphrase_strength, PassphraseStrength};

pub const HEADER_FILE: &str = "header.json";
pub const DATABASE_FILE: &str = "vault.db";
pub const FORMAT_VERSION: u32 = 1;
pub const MIN_PASSPHRASE_CHARS: usize = 8;

const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const KEY_LEN: usize = 32;
const AAD_DOMAIN: &[u8] = b"horus/vault-header/v1";
const RECOVERY_AAD_DOMAIN: &[u8] = b"horus/vault-header/recovery/v1";
const DB_KEY_INFO: &[u8] = b"horus/v1/database-key";
/// The key that wraps each document's own file key. Derived from the database
/// key, which is itself derived from the DEK, so it is unchanged by a
/// passphrase change or a recovery.
const FILES_KEY_INFO: &[u8] = b"horus/v1/files-key";

/// Argon2id parameters, stored in the header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfParams {
    pub m_cost_kib: u32,
    pub t_cost: u32,
    pub p_cost: u32,
}

impl KdfParams {
    /// OWASP minimum for Argon2id (19 MiB, 2 iterations, 1 lane).
    pub const OWASP_MIN: KdfParams = KdfParams {
        m_cost_kib: 19 * 1024,
        t_cost: 2,
        p_cost: 1,
    };
    /// Default for new vaults: 64 MiB, 3 iterations, 1 lane.
    pub const DEFAULT: KdfParams = KdfParams {
        m_cost_kib: 64 * 1024,
        t_cost: 3,
        p_cost: 1,
    };
    // Upper bounds stop a tampered header from demanding absurd resources.
    const MAX_M_COST_KIB: u32 = 1024 * 1024;
    const MAX_T_COST: u32 = 64;
    const MAX_P_COST: u32 = 16;

    fn validate(&self) -> Result<()> {
        let min = Self::OWASP_MIN;
        let ok = self.m_cost_kib >= min.m_cost_kib
            && self.t_cost >= min.t_cost
            && self.p_cost >= min.p_cost
            && self.m_cost_kib <= Self::MAX_M_COST_KIB
            && self.t_cost <= Self::MAX_T_COST
            && self.p_cost <= Self::MAX_P_COST;
        if ok {
            Ok(())
        } else {
            Err(Error::HeaderInvalid(
                "argon2 parameters out of range".into(),
            ))
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Header {
    format_version: u32,
    device_id: Uuid,
    kdf: KdfHeader,
    wrapped_dek: WrappedDek,
    /// The same data key wrapped under the recovery key, if one was issued.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    recovery: Option<WrappedDek>,
}

#[derive(Debug, Serialize, Deserialize)]
struct KdfHeader {
    algorithm: String,
    #[serde(flatten)]
    params: KdfParams,
    salt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WrappedDek {
    algorithm: String,
    nonce: String,
    ciphertext: String,
}

/// The 256-bit key handed to SQLCipher. Zeroed on drop. Cloning keeps a second
/// copy in memory while the vault is unlocked, which backup verification needs
/// to open a backup read-only; both copies are zeroed when dropped.
#[derive(Clone)]
pub struct DatabaseKey(Zeroizing<[u8; KEY_LEN]>);

impl DatabaseKey {
    pub(crate) fn expose(&self) -> &[u8; KEY_LEN] {
        &self.0
    }

    /// The key used to wrap document file keys. It comes from the database key,
    /// so it survives a passphrase change exactly as the database does.
    pub(crate) fn files_key(&self) -> Result<FilesKey> {
        let mut out = Zeroizing::new([0u8; KEY_LEN]);
        Hkdf::<Sha256>::new(None, &self.0[..])
            .expand(FILES_KEY_INFO, &mut out[..])
            .map_err(|_| Error::Crypto("files key derivation failed"))?;
        Ok(FilesKey(out))
    }

    /// Wrap raw bytes; used by tests and by the store.
    pub fn from_bytes(bytes: [u8; KEY_LEN]) -> Self {
        Self(Zeroizing::new(bytes))
    }
}

/// The key that wraps each document version's random file key. Zeroed on drop.
pub struct FilesKey(Zeroizing<[u8; KEY_LEN]>);

impl FilesKey {
    pub(crate) fn expose(&self) -> &[u8; KEY_LEN] {
        &self.0
    }
}

impl std::fmt::Debug for FilesKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FilesKey(<redacted>)")
    }
}

impl std::fmt::Debug for DatabaseKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DatabaseKey(<redacted>)")
    }
}

/// What a successful create or unlock yields. Keys never leave Rust.
#[derive(Debug)]
pub struct UnlockedVault {
    pub device_id: Uuid,
    pub database_key: DatabaseKey,
    pub database_path: PathBuf,
    /// Set only by creation: the new vault's recovery key, to show once.
    pub recovery_key: Option<RecoveryKey>,
}

pub fn header_path(dir: &Path) -> PathBuf {
    dir.join(HEADER_FILE)
}

pub fn database_path(dir: &Path) -> PathBuf {
    dir.join(DATABASE_FILE)
}

pub fn exists(dir: &Path) -> bool {
    header_path(dir).is_file()
}

/// Create a vault in `dir` with the default Argon2 parameters.
///
/// `prepare` runs with the derived keys *before* the header is published; it
/// is where the caller creates and migrates the database. See
/// [`create_with_params`] for the exact protocol.
pub fn create<T>(
    dir: &Path,
    passphrase: &SecretString,
    prepare: impl FnOnce(&UnlockedVault) -> Result<T>,
) -> Result<(UnlockedVault, T)> {
    create_with_params(dir, passphrase, KdfParams::DEFAULT, prepare)
}

/// Create a vault atomically.
///
/// 1. Anything named `header.json*` or `vault.db*` in `dir` means
///    [`Error::VaultExists`]; nothing is touched.
/// 2. `vault.db` is claimed with create-new (so a concurrent creator loses).
/// 3. Keys are derived and `prepare` builds the database under them.
/// 4. The header is written to a temp file, fsynced, linked into place without
///    overwriting, and the directory is fsynced. The header is published last,
///    so a vault either has a header and a usable database or has no header.
///
/// On any failure after step 1 the files this call created are removed. Files
/// it did not create are never touched.
pub fn create_with_params<T>(
    dir: &Path,
    passphrase: &SecretString,
    params: KdfParams,
    prepare: impl FnOnce(&UnlockedVault) -> Result<T>,
) -> Result<(UnlockedVault, T)> {
    if passphrase.expose_secret().chars().count() < MIN_PASSPHRASE_CHARS {
        return Err(Error::PassphraseTooShort {
            min: MIN_PASSPHRASE_CHARS,
        });
    }
    params.validate()?;
    if leftovers_exist(dir)? {
        return Err(Error::VaultExists);
    }

    let mut created = Created::default();
    match create_steps(dir, passphrase, params, prepare, &mut created) {
        Ok(done) => Ok(done),
        Err(err) => {
            created.remove(dir);
            Err(err)
        }
    }
}

/// Files this creation call made, so a failure removes exactly those.
#[derive(Default)]
struct Created {
    dir: bool,
    database: bool,
    header_tmp: bool,
    header: bool,
}

impl Created {
    fn remove(&self, dir: &Path) {
        // Best effort: the original error is what the caller needs to see.
        if self.header {
            let _ = fs::remove_file(header_path(dir));
        }
        if self.header_tmp {
            let _ = fs::remove_file(header_tmp_path(dir));
        }
        if self.database {
            for suffix in ["", "-wal", "-shm", "-journal"] {
                let _ = fs::remove_file(dir.join(format!("{DATABASE_FILE}{suffix}")));
            }
        }
        if self.dir {
            let _ = fs::remove_dir(dir);
        }
    }
}

fn leftovers_exist(dir: &Path) -> Result<bool> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    for entry in entries {
        let name = entry?.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(HEADER_FILE) || name.starts_with(DATABASE_FILE) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn create_steps<T>(
    dir: &Path,
    passphrase: &SecretString,
    params: KdfParams,
    prepare: impl FnOnce(&UnlockedVault) -> Result<T>,
    created: &mut Created,
) -> Result<(UnlockedVault, T)> {
    if !dir.exists() {
        fs::create_dir_all(dir)?;
        created.dir = true;
    }
    // Claim the database path. An empty file is a valid new SQLite database.
    claim_new_file(&database_path(dir)).map_err(exists_or_io)?;
    created.database = true;

    let mut salt = [0u8; SALT_LEN];
    rand::fill(&mut salt[..]);
    let mut dek = Zeroizing::new([0u8; KEY_LEN]);
    rand::fill(&mut dek[..]);
    let device_id = Uuid::now_v7();

    let recovery_key = RecoveryKey::generate();
    let header = Header {
        format_version: FORMAT_VERSION,
        device_id,
        kdf: KdfHeader {
            algorithm: "argon2id".into(),
            params,
            salt: B64.encode(salt),
        },
        wrapped_dek: wrap_dek(
            &derive_kek(passphrase, &salt, params)?,
            &dek,
            &header_aad(FORMAT_VERSION, &device_id, params, &salt),
        )?,
        recovery: Some(wrap_dek(
            &recovery_key.wrap_key()?,
            &dek,
            &recovery_aad(&device_id),
        )?),
    };
    let unlocked = UnlockedVault {
        device_id,
        database_key: derive_database_key(&dek)?,
        database_path: database_path(dir),
        recovery_key: Some(recovery_key),
    };

    let value = prepare(&unlocked)?;
    if let Err(e) = publish_header(dir, &header, created) {
        // The caller's value (an open database) must be closed before the
        // database files are removed.
        drop(value);
        return Err(e);
    }
    Ok((unlocked, value))
}

fn claim_new_file(path: &Path) -> std::io::Result<()> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(drop)
}

fn exists_or_io(e: std::io::Error) -> Error {
    if e.kind() == std::io::ErrorKind::AlreadyExists {
        Error::VaultExists
    } else {
        e.into()
    }
}

/// Unlock the vault in `dir`.
pub fn unlock(dir: &Path, passphrase: &SecretString) -> Result<UnlockedVault> {
    let header = read_header(dir)?;
    let dek = unwrap_with_passphrase(&header, passphrase)?;
    unlocked(dir, &header, &dek)
}

/// Whether the vault has a recovery key. Vaults made before recovery keys
/// existed have none until one is issued with [`new_recovery_key`].
pub fn has_recovery_key(dir: &Path) -> Result<bool> {
    Ok(read_header(dir)?.recovery.is_some())
}

/// Replace the passphrase. The recovery key keeps working.
pub fn change_passphrase(dir: &Path, current: &SecretString, new: &SecretString) -> Result<()> {
    let mut header = read_header(dir)?;
    let dek = unwrap_with_passphrase(&header, current)?;
    rewrap_under_passphrase(&mut header, &dek, new)?;
    replace_header(dir, &header)
}

/// Forgotten passphrase: unwrap the data key with the recovery key, set a new
/// passphrase and return the vault unlocked. The recovery key stays valid.
pub fn recover(
    dir: &Path,
    recovery_key: &RecoveryKey,
    new: &SecretString,
) -> Result<UnlockedVault> {
    let mut header = read_header(dir)?;
    let slot = header.recovery.as_ref().ok_or(Error::NoRecoveryKey)?;
    let dek = unwrap_dek(
        &recovery_key.wrap_key()?,
        slot,
        &recovery_aad(&header.device_id),
    )?;
    rewrap_under_passphrase(&mut header, &dek, new)?;
    replace_header(dir, &header)?;
    unlocked(dir, &header, &dek)
}

/// Issue a new recovery key, proving ownership with the passphrase. Any
/// earlier recovery key stops working.
pub fn new_recovery_key(dir: &Path, passphrase: &SecretString) -> Result<RecoveryKey> {
    let mut header = read_header(dir)?;
    let dek = unwrap_with_passphrase(&header, passphrase)?;
    let recovery_key = RecoveryKey::generate();
    header.recovery = Some(wrap_dek(
        &recovery_key.wrap_key()?,
        &dek,
        &recovery_aad(&header.device_id),
    )?);
    replace_header(dir, &header)?;
    Ok(recovery_key)
}

type Dek = Zeroizing<[u8; KEY_LEN]>;

fn unlocked(dir: &Path, header: &Header, dek: &Dek) -> Result<UnlockedVault> {
    Ok(UnlockedVault {
        device_id: header.device_id,
        database_key: derive_database_key(dek)?,
        database_path: database_path(dir),
        recovery_key: None,
    })
}

fn unwrap_with_passphrase(header: &Header, passphrase: &SecretString) -> Result<Dek> {
    let salt = decode_fixed::<SALT_LEN>(&header.kdf.salt, "salt")?;
    header.kdf.params.validate()?;
    let kek = derive_kek(passphrase, &salt, header.kdf.params)?;
    let aad = header_aad(
        header.format_version,
        &header.device_id,
        header.kdf.params,
        &salt,
    );
    unwrap_dek(&kek, &header.wrapped_dek, &aad)
}

/// Wrap `dek` under a new passphrase with a fresh salt, keeping the vault's
/// Argon2 parameters.
fn rewrap_under_passphrase(header: &mut Header, dek: &Dek, new: &SecretString) -> Result<()> {
    if new.expose_secret().chars().count() < MIN_PASSPHRASE_CHARS {
        return Err(Error::PassphraseTooShort {
            min: MIN_PASSPHRASE_CHARS,
        });
    }
    let params = header.kdf.params;
    params.validate()?;
    let mut salt = [0u8; SALT_LEN];
    rand::fill(&mut salt[..]);
    header.wrapped_dek = wrap_dek(
        &derive_kek(new, &salt, params)?,
        dek,
        &header_aad(header.format_version, &header.device_id, params, &salt),
    )?;
    header.kdf.salt = B64.encode(salt);
    Ok(())
}

fn wrap_dek(key: &Dek, dek: &Dek, aad: &[u8]) -> Result<WrappedDek> {
    let mut nonce = [0u8; NONCE_LEN];
    rand::fill(&mut nonce[..]);
    let ciphertext = XChaCha20Poly1305::new_from_slice(&key[..])
        .map_err(|_| Error::Crypto("invalid key length"))?
        .encrypt(&XNonce::from(nonce), Payload { msg: &dek[..], aad })
        .map_err(|_| Error::Crypto("failed to wrap the data key"))?;
    Ok(WrappedDek {
        algorithm: "xchacha20poly1305".into(),
        nonce: B64.encode(nonce),
        ciphertext: B64.encode(ciphertext),
    })
}

/// A failed decryption means a wrong key or a modified header; the two
/// cannot be told apart by design.
fn unwrap_dek(key: &Dek, wrapped: &WrappedDek, aad: &[u8]) -> Result<Dek> {
    if wrapped.algorithm != "xchacha20poly1305" {
        return Err(Error::HeaderInvalid("unknown algorithm".into()));
    }
    let nonce = decode_fixed::<NONCE_LEN>(&wrapped.nonce, "nonce")?;
    let ciphertext = B64
        .decode(&wrapped.ciphertext)
        .map_err(|_| Error::HeaderInvalid("ciphertext is not valid base64".into()))?;
    let plain = XChaCha20Poly1305::new_from_slice(&key[..])
        .map_err(|_| Error::Crypto("invalid key length"))?
        .decrypt(
            &XNonce::from(nonce),
            Payload {
                msg: &ciphertext,
                aad,
            },
        )
        .map_err(|_| Error::WrongPassphrase)?;
    let plain = Zeroizing::new(plain);
    Ok(Zeroizing::new(plain[..].try_into().map_err(|_| {
        Error::HeaderInvalid("data key has the wrong length".into())
    })?))
}

fn recovery_aad(device_id: &Uuid) -> Vec<u8> {
    [RECOVERY_AAD_DOMAIN, device_id.as_bytes()].concat()
}

fn derive_kek(
    passphrase: &SecretString,
    salt: &[u8],
    params: KdfParams,
) -> Result<Zeroizing<[u8; KEY_LEN]>> {
    let argon_params = Params::new(
        params.m_cost_kib,
        params.t_cost,
        params.p_cost,
        Some(KEY_LEN),
    )
    .map_err(|_| Error::HeaderInvalid("argon2 parameters rejected".into()))?;
    let mut kek = Zeroizing::new([0u8; KEY_LEN]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, argon_params)
        .hash_password_into(passphrase.expose_secret().as_bytes(), salt, &mut kek[..])
        .map_err(|_| Error::Crypto("key derivation failed"))?;
    Ok(kek)
}

fn derive_database_key(dek: &[u8; KEY_LEN]) -> Result<DatabaseKey> {
    let mut out = Zeroizing::new([0u8; KEY_LEN]);
    Hkdf::<Sha256>::new(None, dek)
        .expand(DB_KEY_INFO, &mut out[..])
        .map_err(|_| Error::Crypto("database key derivation failed"))?;
    Ok(DatabaseKey(out))
}

/// Associated data: a fixed encoding of every non-secret header field.
fn header_aad(version: u32, device_id: &Uuid, params: KdfParams, salt: &[u8]) -> Vec<u8> {
    let mut aad = Vec::with_capacity(AAD_DOMAIN.len() + 4 + 16 + 12 + salt.len());
    aad.extend_from_slice(AAD_DOMAIN);
    aad.extend_from_slice(&version.to_be_bytes());
    aad.extend_from_slice(device_id.as_bytes());
    aad.extend_from_slice(&params.m_cost_kib.to_be_bytes());
    aad.extend_from_slice(&params.t_cost.to_be_bytes());
    aad.extend_from_slice(&params.p_cost.to_be_bytes());
    aad.extend_from_slice(salt);
    aad
}

fn decode_fixed<const N: usize>(value: &str, what: &str) -> Result<[u8; N]> {
    B64.decode(value)
        .ok()
        .and_then(|v| <[u8; N]>::try_from(v).ok())
        .ok_or_else(|| Error::HeaderInvalid(format!("{what} has the wrong format")))
}

fn read_header(dir: &Path) -> Result<Header> {
    let bytes = match fs::read(header_path(dir)) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Error::VaultNotFound),
        Err(e) => return Err(e.into()),
    };
    let header: Header = serde_json::from_slice(&bytes)
        .map_err(|e| Error::HeaderInvalid(format!("not valid header JSON ({e})")))?;
    if header.format_version != FORMAT_VERSION {
        return Err(Error::UnsupportedVersion(header.format_version));
    }
    if header.kdf.algorithm != "argon2id" || header.wrapped_dek.algorithm != "xchacha20poly1305" {
        return Err(Error::HeaderInvalid("unknown algorithm".into()));
    }
    Ok(header)
}

fn header_tmp_path(dir: &Path) -> PathBuf {
    dir.join(format!("{HEADER_FILE}.tmp"))
}

/// Publish the header: temp file, fsync, hard-link into place (fails if a
/// header appeared meanwhere, never overwrites), remove the temp name, fsync
/// the directory.
fn publish_header(dir: &Path, header: &Header, created: &mut Created) -> Result<()> {
    let json = serde_json::to_vec_pretty(header)
        .map_err(|e| Error::HeaderInvalid(format!("cannot encode header ({e})")))?;
    let tmp = header_tmp_path(dir);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(exists_or_io)?;
    created.header_tmp = true;
    file.write_all(&json)?;
    file.sync_all()?;
    drop(file);
    fs::hard_link(&tmp, header_path(dir)).map_err(exists_or_io)?;
    created.header = true;
    fs::remove_file(&tmp)?;
    created.header_tmp = false;
    sync_dir(dir)?;
    Ok(())
}

/// Flush one file. Opening read-only is not enough on Windows: its
/// `FlushFileBuffers` needs a writable handle.
pub(crate) fn sync_file(path: &Path) -> Result<()> {
    fs::OpenOptions::new().write(true).open(path)?.sync_all()?;
    Ok(())
}

/// Flush a directory entry. Unix needs this; Windows rejects a directory
/// handle in `FlushFileBuffers`, so there is nothing useful to do there.
pub(crate) fn sync_dir(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        fs::File::open(dir)?.sync_all()?;
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
    Ok(())
}

/// Replace an existing header: write a temp file, fsync it, rename it over the
/// header (atomic, so a crash leaves either the old or the new one), and fsync
/// the directory.
fn replace_header(dir: &Path, header: &Header) -> Result<()> {
    let json = serde_json::to_vec_pretty(header)
        .map_err(|e| Error::HeaderInvalid(format!("cannot encode header ({e})")))?;
    let tmp = header_tmp_path(dir);
    let mut file = fs::File::create(&tmp)?;
    file.write_all(&json)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, header_path(dir))?;
    sync_dir(dir)?;
    Ok(())
}

/// Copy the header as it is now (used by backups).
pub(crate) fn copy_header(dir: &Path, to: &Path) -> Result<()> {
    fs::copy(header_path(dir), to)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pass(s: &str) -> SecretString {
        SecretString::from(s.to_owned())
    }

    fn fast_create(dir: &Path, p: &str) -> Result<UnlockedVault> {
        create_with_params(dir, &pass(p), KdfParams::OWASP_MIN, |_| Ok(())).map(|(v, ())| v)
    }

    #[test]
    fn create_then_unlock_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let created = fast_create(dir.path(), "correct horse battery").unwrap();
        assert!(exists(dir.path()));
        let unlocked = unlock(dir.path(), &pass("correct horse battery")).unwrap();
        assert_eq!(created.device_id, unlocked.device_id);
        assert_eq!(created.device_id.get_version_num(), 7);
        assert_eq!(
            created.database_key.expose(),
            unlocked.database_key.expose()
        );
    }

    #[test]
    fn wrong_passphrase_is_a_typed_error() {
        let dir = tempfile::tempdir().unwrap();
        fast_create(dir.path(), "correct horse battery").unwrap();
        let err = unlock(dir.path(), &pass("incorrect horse battery")).unwrap_err();
        assert!(matches!(err, Error::WrongPassphrase), "{err:?}");
    }

    #[test]
    fn short_passphrase_and_second_create_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(
            fast_create(dir.path(), "short"),
            Err(Error::PassphraseTooShort { .. })
        ));
        fast_create(dir.path(), "correct horse battery").unwrap();
        assert!(matches!(
            fast_create(dir.path(), "another long phrase"),
            Err(Error::VaultExists)
        ));
    }

    #[test]
    fn leftover_database_without_header_is_vault_exists_and_untouched() {
        for name in ["vault.db", "vault.db-wal", "vault.db-shm"] {
            let dir = tempfile::tempdir().unwrap();
            let leftover = dir.path().join(name);
            fs::write(&leftover, b"precious bytes").unwrap();
            let err = fast_create(dir.path(), "correct horse battery").unwrap_err();
            assert!(matches!(err, Error::VaultExists), "{name}: {err:?}");
            assert_eq!(fs::read(&leftover).unwrap(), b"precious bytes");
            assert!(!header_path(dir.path()).exists());
        }
    }

    #[test]
    fn failure_during_creation_leaves_no_files_behind() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("fresh-vault-dir");
        let err = create_with_params(
            &target,
            &pass("correct horse battery"),
            KdfParams::OWASP_MIN,
            |v| {
                // The database exists by now; fail like a broken migration.
                assert!(v.database_path.exists());
                Err::<(), _>(Error::DatabaseUnreadable)
            },
        )
        .unwrap_err();
        assert!(matches!(err, Error::DatabaseUnreadable));
        assert!(!target.exists(), "directory this call made is removed");

        // In a directory that already existed, only our files go away.
        let keep = dir.path().join("unrelated.txt");
        fs::write(&keep, b"mine").unwrap();
        create_with_params(
            dir.path(),
            &pass("correct horse battery"),
            KdfParams::OWASP_MIN,
            |_| Err::<(), _>(Error::DatabaseUnreadable),
        )
        .unwrap_err();
        assert!(!header_path(dir.path()).exists());
        assert!(!database_path(dir.path()).exists());
        assert!(!header_tmp_path(dir.path()).exists());
        assert_eq!(fs::read(&keep).unwrap(), b"mine");
        // And creation can then succeed.
        fast_create(dir.path(), "correct horse battery").unwrap();
    }

    #[test]
    fn unlock_without_vault_reports_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let err = unlock(dir.path(), &pass("correct horse battery")).unwrap_err();
        assert!(matches!(err, Error::VaultNotFound));
    }

    fn tamper(dir: &Path, edit: impl FnOnce(&mut serde_json::Value)) {
        let path = header_path(dir);
        let mut v: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        edit(&mut v);
        fs::write(path, serde_json::to_vec(&v).unwrap()).unwrap();
    }

    #[test]
    fn tampered_header_fails_unlock() {
        let good = "correct horse battery";

        // Authenticated field changed (device ID): AEAD tag check fails.
        let dir = tempfile::tempdir().unwrap();
        fast_create(dir.path(), good).unwrap();
        tamper(dir.path(), |v| {
            v["device_id"] = Uuid::now_v7().to_string().into();
        });
        assert!(matches!(
            unlock(dir.path(), &pass(good)),
            Err(Error::WrongPassphrase)
        ));

        // Ciphertext bit flip.
        let dir = tempfile::tempdir().unwrap();
        fast_create(dir.path(), good).unwrap();
        tamper(dir.path(), |v| {
            let ct = v["wrapped_dek"]["ciphertext"].as_str().unwrap().to_owned();
            let mut raw = B64.decode(ct).unwrap();
            raw[0] ^= 1;
            v["wrapped_dek"]["ciphertext"] = B64.encode(raw).into();
        });
        assert!(matches!(
            unlock(dir.path(), &pass(good)),
            Err(Error::WrongPassphrase)
        ));

        // Argon2 parameters changed to another valid value.
        let dir = tempfile::tempdir().unwrap();
        fast_create(dir.path(), good).unwrap();
        tamper(dir.path(), |v| {
            v["kdf"]["t_cost"] = 3.into();
        });
        assert!(matches!(
            unlock(dir.path(), &pass(good)),
            Err(Error::WrongPassphrase)
        ));

        // Downgraded parameters, unknown version and garbage fail loudly too.
        let dir = tempfile::tempdir().unwrap();
        fast_create(dir.path(), good).unwrap();
        tamper(dir.path(), |v| {
            v["kdf"]["m_cost_kib"] = 8.into();
        });
        assert!(matches!(
            unlock(dir.path(), &pass(good)),
            Err(Error::HeaderInvalid(_))
        ));
        tamper(dir.path(), |v| {
            v["kdf"]["m_cost_kib"] = KdfParams::OWASP_MIN.m_cost_kib.into();
            v["format_version"] = 2.into();
        });
        assert!(matches!(
            unlock(dir.path(), &pass(good)),
            Err(Error::UnsupportedVersion(2))
        ));
        fs::write(header_path(dir.path()), b"not json").unwrap();
        assert!(matches!(
            unlock(dir.path(), &pass(good)),
            Err(Error::HeaderInvalid(_))
        ));
    }

    #[test]
    fn changing_the_passphrase_keeps_the_same_database_key() {
        let dir = tempfile::tempdir().unwrap();
        let created = fast_create(dir.path(), "first passphrase").unwrap();
        assert!(matches!(
            change_passphrase(
                dir.path(),
                &pass("not the passphrase"),
                &pass("second passphrase")
            ),
            Err(Error::WrongPassphrase)
        ));
        assert!(matches!(
            change_passphrase(dir.path(), &pass("first passphrase"), &pass("short")),
            Err(Error::PassphraseTooShort { .. })
        ));
        // Failed attempts changed nothing.
        unlock(dir.path(), &pass("first passphrase")).unwrap();

        change_passphrase(
            dir.path(),
            &pass("first passphrase"),
            &pass("second passphrase"),
        )
        .unwrap();
        assert!(matches!(
            unlock(dir.path(), &pass("first passphrase")),
            Err(Error::WrongPassphrase)
        ));
        let reopened = unlock(dir.path(), &pass("second passphrase")).unwrap();
        assert_eq!(
            reopened.database_key.expose(),
            created.database_key.expose()
        );
        assert!(!header_tmp_path(dir.path()).exists());
    }

    #[test]
    fn the_recovery_key_sets_a_new_passphrase_and_survives_a_passphrase_change() {
        let dir = tempfile::tempdir().unwrap();
        let mut created = fast_create(dir.path(), "forgotten passphrase").unwrap();
        let key = created
            .recovery_key
            .take()
            .expect("creation issues a recovery key");
        assert!(has_recovery_key(dir.path()).unwrap());
        // Unlocking never hands the recovery key out again.
        assert!(unlock(dir.path(), &pass("forgotten passphrase"))
            .unwrap()
            .recovery_key
            .is_none());

        let typed = RecoveryKey::parse(&key.to_text()).unwrap();
        let recovered = recover(dir.path(), &typed, &pass("brand new passphrase")).unwrap();
        assert_eq!(
            recovered.database_key.expose(),
            created.database_key.expose()
        );
        assert!(matches!(
            unlock(dir.path(), &pass("forgotten passphrase")),
            Err(Error::WrongPassphrase)
        ));
        unlock(dir.path(), &pass("brand new passphrase")).unwrap();

        // Still valid after recovering and after a normal passphrase change.
        change_passphrase(
            dir.path(),
            &pass("brand new passphrase"),
            &pass("third passphrase"),
        )
        .unwrap();
        recover(dir.path(), &typed, &pass("fourth passphrase")).unwrap();

        let stranger = RecoveryKey::generate();
        assert!(matches!(
            recover(dir.path(), &stranger, &pass("attacker passphrase")),
            Err(Error::WrongPassphrase)
        ));
        unlock(dir.path(), &pass("fourth passphrase")).unwrap();
    }

    #[test]
    fn a_new_recovery_key_replaces_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let mut created = fast_create(dir.path(), "correct horse battery").unwrap();
        let old = created.recovery_key.take().unwrap();
        assert!(matches!(
            new_recovery_key(dir.path(), &pass("wrong passphrase")),
            Err(Error::WrongPassphrase)
        ));
        let new = new_recovery_key(dir.path(), &pass("correct horse battery")).unwrap();
        assert!(matches!(
            recover(dir.path(), &old, &pass("another passphrase")),
            Err(Error::WrongPassphrase)
        ));
        recover(dir.path(), &new, &pass("another passphrase")).unwrap();
    }

    #[test]
    fn a_vault_from_before_recovery_keys_still_opens_and_can_get_one() {
        let dir = tempfile::tempdir().unwrap();
        fast_create(dir.path(), "correct horse battery").unwrap();
        tamper(dir.path(), |h| {
            h.as_object_mut().unwrap().remove("recovery");
        });
        unlock(dir.path(), &pass("correct horse battery")).unwrap();
        assert!(!has_recovery_key(dir.path()).unwrap());
        assert!(matches!(
            recover(
                dir.path(),
                &RecoveryKey::generate(),
                &pass("another passphrase")
            ),
            Err(Error::NoRecoveryKey)
        ));
        let key = new_recovery_key(dir.path(), &pass("correct horse battery")).unwrap();
        recover(dir.path(), &key, &pass("another passphrase")).unwrap();
    }

    #[test]
    fn the_header_never_contains_the_recovery_key() {
        let dir = tempfile::tempdir().unwrap();
        let mut created = fast_create(dir.path(), "correct horse battery").unwrap();
        let text = created.recovery_key.take().unwrap().to_text();
        let header = fs::read_to_string(header_path(dir.path())).unwrap();
        assert!(!header.contains(text.as_str()));
        assert!(!header.contains(&text.replace('-', "")));
    }
}
