use horus_core::Error as CoreError;
use serde::Serialize;
use specta::Type;

/// Stable, machine-readable error codes. The UI branches on these strings;
/// never rename one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Locked,
    WrongPassphrase,
    PassphraseTooShort,
    VaultExists,
    VaultNotFound,
    InvalidInput,
    NotFound,
    Unavailable,
    /// No application is set to open the file; its folder was opened instead.
    NoApp,
    RecoveryKeyInvalid,
    NoRecoveryKey,
    Corrupt,
    Busy,
    Internal,
}

/// The single error type that crosses the IPC boundary.
#[derive(Debug, Serialize, Type)]
pub struct IpcError {
    pub code: ErrorCode,
    pub message: String,
}

impl IpcError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn locked() -> Self {
        Self::new(ErrorCode::Locked, "the vault is locked")
    }

    pub fn internal() -> Self {
        Self::new(ErrorCode::Internal, "internal error")
    }
}

impl From<CoreError> for IpcError {
    fn from(err: CoreError) -> Self {
        let code = match &err {
            CoreError::WrongPassphrase => ErrorCode::WrongPassphrase,
            CoreError::PassphraseTooShort { .. } => ErrorCode::PassphraseTooShort,
            CoreError::VaultExists => ErrorCode::VaultExists,
            CoreError::VaultNotFound => ErrorCode::VaultNotFound,
            CoreError::InvalidInput(_) | CoreError::InboxFull(_) | CoreError::ProjectFull(_) => {
                ErrorCode::InvalidInput
            }
            CoreError::PageNotFound(_)
            | CoreError::KeyNotFound(_)
            | CoreError::ProjectNotFound(_)
            | CoreError::BackupNotFound(_) => ErrorCode::NotFound,
            CoreError::RecoveryKeyInvalid => ErrorCode::RecoveryKeyInvalid,
            CoreError::NoRecoveryKey => ErrorCode::NoRecoveryKey,
            CoreError::FolderUnavailable
            | CoreError::Embedding(_)
            | CoreError::Connector(_)
            | CoreError::ClipboardUnavailable => ErrorCode::Unavailable,
            CoreError::HeaderInvalid(_)
            | CoreError::UnsupportedVersion(_)
            | CoreError::DatabaseUnreadable => ErrorCode::Corrupt,
            CoreError::Crypto(_)
            | CoreError::Document(_)
            | CoreError::Database(_)
            | CoreError::Io(_) => ErrorCode::Internal,
        };
        // Internal failures get a fixed message so details such as paths or
        // SQL text never reach the webview.
        if code == ErrorCode::Internal {
            internal_for(&err)
        } else {
            Self::new(code, err.to_string())
        }
    }
}

/// The webview's view of an internal failure. Debug builds (`pnpm dev`) say
/// what failed, so a bug can be found; a release build never does.
#[cfg(debug_assertions)]
fn internal_for(err: &CoreError) -> IpcError {
    eprintln!("horus: internal error: {err}");
    IpcError::new(ErrorCode::Internal, format!("internal error: {err}"))
}

#[cfg(not(debug_assertions))]
fn internal_for(_err: &CoreError) -> IpcError {
    IpcError::internal()
}
