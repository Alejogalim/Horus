//! The door's fixed error set, shared by MCP and HTTP.
//!
//! Both transports report the same codes and the same shape, so a client can
//! code against one contract: `{"error": {"code": "...", "message": "..."}}`.
//! Messages never contain page content, tokens or paths.

use serde::Serialize;
use serde_json::json;

/// The fixed codes of API version `v1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DoorErrorCode {
    /// The token is missing, unknown or revoked.
    Unauthorized,
    /// The app's scopes do not allow this request.
    Forbidden,
    /// The vault is locked, so no data can be read.
    Locked,
    /// The tool or page does not exist, or the app may not see it.
    NotFound,
    /// The request itself is malformed.
    InvalidInput,
    /// Too many requests for this token; try again after `Retry-After`.
    RateLimited,
    /// An optional local part of Horus is not set up, such as the embedding
    /// model. Retrying after the owner sets it up may work.
    Unavailable,
    /// Something failed inside Horus.
    Internal,
}

impl DoorErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            DoorErrorCode::Unauthorized => "unauthorized",
            DoorErrorCode::Forbidden => "forbidden",
            DoorErrorCode::Locked => "locked",
            DoorErrorCode::NotFound => "not_found",
            DoorErrorCode::InvalidInput => "invalid_input",
            DoorErrorCode::RateLimited => "rate_limited",
            DoorErrorCode::Unavailable => "unavailable",
            DoorErrorCode::Internal => "internal",
        }
    }
}

/// One refused or failed door request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoorError {
    pub code: DoorErrorCode,
    pub message: String,
    /// Seconds the client should wait, for [`DoorErrorCode::RateLimited`].
    pub retry_after: Option<u64>,
}

pub type DoorResult<T> = std::result::Result<T, DoorError>;

impl DoorError {
    pub fn new(code: DoorErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            retry_after: None,
        }
    }

    pub fn unauthorized() -> Self {
        Self::new(
            DoorErrorCode::Unauthorized,
            "that token is not valid for this Horus vault",
        )
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(DoorErrorCode::Forbidden, message)
    }

    /// The one message every transport gives when the vault is locked.
    pub fn locked() -> Self {
        Self::new(
            DoorErrorCode::Locked,
            "Horus is locked. Unlock Horus, then try again.",
        )
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(DoorErrorCode::NotFound, message)
    }

    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::new(DoorErrorCode::InvalidInput, message)
    }

    pub fn rate_limited(retry_after_seconds: u64) -> Self {
        Self {
            code: DoorErrorCode::RateLimited,
            message: format!("too many requests; try again in {retry_after_seconds} seconds"),
            retry_after: Some(retry_after_seconds),
        }
    }

    /// A feature that needs a local, optional resource (currently the embedding
    /// model) is not set up. The message is a sentence the client can show.
    pub fn unavailable(message: impl Into<String>) -> Self {
        Self::new(DoorErrorCode::Unavailable, message)
    }

    pub fn internal() -> Self {
        Self::new(DoorErrorCode::Internal, "internal error")
    }

    /// The JSON body of an error, in the shape both transports send.
    pub fn to_json(&self) -> serde_json::Value {
        json!({
            "error": {
                "code": self.code.as_str(),
                "message": self.message,
            }
        })
    }

    /// The HTTP status that matches this code.
    pub fn http_status(&self) -> u16 {
        match self.code {
            DoorErrorCode::Unauthorized => 401,
            DoorErrorCode::Forbidden => 403,
            DoorErrorCode::Locked => 423,
            DoorErrorCode::NotFound => 404,
            DoorErrorCode::InvalidInput => 400,
            DoorErrorCode::RateLimited => 429,
            DoorErrorCode::Unavailable => 503,
            DoorErrorCode::Internal => 500,
        }
    }
}

impl From<crate::Error> for DoorError {
    fn from(err: crate::Error) -> Self {
        match err {
            crate::Error::PageNotFound(_) | crate::Error::ProjectNotFound(_) => {
                DoorError::not_found("that page does not exist")
            }
            crate::Error::InvalidInput(message) => DoorError::invalid_input(message),
            // A full Inbox or project is not the token bucket's doing and
            // retrying will not help until the owner acts, so no `Retry-After`.
            crate::Error::InboxFull(message) => DoorError::new(DoorErrorCode::RateLimited, message),
            crate::Error::ProjectFull(message) => {
                DoorError::new(DoorErrorCode::RateLimited, message)
            }
            _ => DoorError::internal(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_stable_strings_and_map_to_http_statuses() {
        let cases = [
            (DoorErrorCode::Unauthorized, "unauthorized", 401),
            (DoorErrorCode::Forbidden, "forbidden", 403),
            (DoorErrorCode::Locked, "locked", 423),
            (DoorErrorCode::NotFound, "not_found", 404),
            (DoorErrorCode::InvalidInput, "invalid_input", 400),
            (DoorErrorCode::RateLimited, "rate_limited", 429),
            (DoorErrorCode::Unavailable, "unavailable", 503),
            (DoorErrorCode::Internal, "internal", 500),
        ];
        for (code, text, status) in cases {
            assert_eq!(code.as_str(), text);
            assert_eq!(DoorError::new(code, "x").http_status(), status);
        }
    }

    #[test]
    fn the_error_body_has_the_documented_shape() {
        let error = DoorError::forbidden("the app may not read this");
        assert_eq!(
            error.to_json(),
            serde_json::json!({
                "error": {
                    "code": "forbidden",
                    "message": "the app may not read this",
                }
            })
        );
    }

    #[test]
    fn rate_limited_says_how_long_to_wait() {
        let error = DoorError::rate_limited(7);
        assert_eq!(error.retry_after, Some(7));
        assert!(error.message.contains("7"));
    }
}
