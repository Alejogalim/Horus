use uuid::Uuid;

pub type Result<T> = std::result::Result<T, Error>;

/// The one error type of this crate. Messages never contain secrets.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Decryption of the wrapped key failed. This covers a wrong passphrase
    /// and a header whose authenticated fields were modified; the two cannot
    /// be told apart by design.
    #[error("wrong passphrase, or the vault header was modified")]
    WrongPassphrase,
    #[error("passphrase must be at least {min} characters")]
    PassphraseTooShort { min: usize },
    #[error("vault header is invalid: {0}")]
    HeaderInvalid(String),
    #[error("unsupported vault format version {0}")]
    UnsupportedVersion(u32),
    #[error("a vault already exists in this location")]
    VaultExists,
    #[error("no vault exists in this location")]
    VaultNotFound,
    #[error("the vault database could not be opened with the derived key")]
    DatabaseUnreadable,
    #[error("invalid input: {0}")]
    InvalidInput(String),
    /// The Inbox is holding as much as it will take until the owner reviews
    /// it. The message says which limit was reached.
    #[error("{0}")]
    InboxFull(String),
    /// A project is holding as much of one thing as it will take until the
    /// owner cleans up. The message says which cap was reached.
    #[error("{0}")]
    ProjectFull(String),
    #[error("page {0} not found")]
    PageNotFound(Uuid),
    #[error("key {0} not found")]
    KeyNotFound(Uuid),
    /// The system clipboard could not be opened or used. The message never
    /// carries clipboard text.
    #[error("the clipboard is not available")]
    ClipboardUnavailable,
    #[error("that is not a valid recovery key: check it for typos")]
    RecoveryKeyInvalid,
    #[error("this vault has no recovery key")]
    NoRecoveryKey,
    #[error("backup {0} not found")]
    BackupNotFound(String),
    #[error("project {0} not found")]
    ProjectNotFound(Uuid),
    #[error("the project folder is not available on this device")]
    FolderUnavailable,
    #[error("connector error: {0}")]
    Connector(String),
    #[error("cryptography error: {0}")]
    Crypto(&'static str),
    #[error("document error: {0}")]
    Document(String),
    /// The local embedding model is missing, could not be loaded, or could not
    /// run. Never carries page text.
    #[error("embedding error: {0}")]
    Embedding(String),
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
}
