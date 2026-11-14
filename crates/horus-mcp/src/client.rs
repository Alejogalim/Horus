//! The helper's side of the local socket.
//!
//! `horus-mcp` is launched by an MCP client (Claude Code, an agent) and talks to
//! the running Horus over a Unix domain socket. This module is the only place
//! that socket protocol lives, so the MCP layer stays a thin translation.
//!
//! Every failure is turned into a sentence the model can act on: "Horus is not
//! running" and "Horus is locked" are different situations with different
//! fixes, and confusing them wastes the owner's time.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use horus_core::door::wire::{self, ErrorBody, Op, SocketRequest, SocketResponse};

/// How long to wait for an answer. A search over a large vault is still far
/// below this; a hung Horus must not hang the MCP client.
const READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// What went wrong, in words a model can pass on to its user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelperError {
    /// The socket file is not there: Horus is not running.
    NotRunning,
    /// The socket is there but refused the connection.
    Refused(String),
    /// Horus answered with one of the door's error codes.
    Door(ErrorBody),
    /// Horus answered something that is not the protocol.
    Protocol(String),
}

impl HelperError {
    /// The sentence an MCP client shows. Every one names the fix.
    pub fn message(&self) -> String {
        match self {
            HelperError::NotRunning => {
                "Horus is not running. Start Horus, unlock the vault, then try again.".to_owned()
            }
            HelperError::Refused(detail) => format!(
                "Horus could not be reached on its local socket ({detail}). Start Horus and try again."
            ),
            HelperError::Door(body) => body.message.clone(),
            HelperError::Protocol(detail) => {
                format!("Horus sent an answer this helper does not understand ({detail}).")
            }
        }
    }

    /// The door's error code, when Horus gave one.
    pub fn code(&self) -> &str {
        match self {
            HelperError::NotRunning | HelperError::Refused(_) => "unavailable",
            HelperError::Protocol(_) => "protocol",
            HelperError::Door(body) => &body.code,
        }
    }
}

/// A connection to the running Horus.
pub struct DoorClient {
    socket: PathBuf,
    token: String,
}

impl DoorClient {
    /// Connect to the socket in `data_dir` with `token`.
    pub fn new(data_dir: &Path, token: String) -> Self {
        Self {
            socket: wire::socket_path(data_dir),
            token,
        }
    }

    /// The tool list, as MCP's `tools/list` needs it.
    pub fn tools_list(&self) -> Result<serde_json::Value, HelperError> {
        match self.request(SocketRequest {
            token: self.token.clone(),
            op: Op::ToolsList,
            tool: None,
            input: None,
        })? {
            SocketResponse::Ok { result, .. } => Ok(result.get("tools").cloned().unwrap_or(result)),
            SocketResponse::Err { error, .. } => Err(HelperError::Door(error)),
        }
    }

    /// Run one tool.
    pub fn call(
        &self,
        tool: &str,
        input: serde_json::Value,
    ) -> Result<serde_json::Value, HelperError> {
        match self.request(SocketRequest {
            token: self.token.clone(),
            op: Op::ToolsCall,
            tool: Some(tool.to_owned()),
            input: Some(input),
        })? {
            SocketResponse::Ok { result, .. } => Ok(result),
            SocketResponse::Err { error, .. } => Err(HelperError::Door(error)),
        }
    }

    /// One line out, one line back.
    fn request(&self, request: SocketRequest) -> Result<SocketResponse, HelperError> {
        let mut stream = connect(&self.socket)?;
        stream
            .set_read_timeout(Some(READ_TIMEOUT))
            .map_err(|error| HelperError::Refused(error.to_string()))?;

        let mut line = serde_json::to_string(&request)
            .map_err(|error| HelperError::Protocol(error.to_string()))?;
        line.push('\n');
        stream
            .write_all(line.as_bytes())
            .map_err(|error| HelperError::Refused(error.to_string()))?;
        stream
            .flush()
            .map_err(|error| HelperError::Refused(error.to_string()))?;

        let mut answer = String::new();
        BufReader::new(stream)
            .read_line(&mut answer)
            .map_err(|error| HelperError::Refused(error.to_string()))?;
        if answer.trim().is_empty() {
            return Err(HelperError::Protocol("the connection closed".into()));
        }
        serde_json::from_str(&answer).map_err(|error| HelperError::Protocol(error.to_string()))
    }
}

#[cfg(unix)]
fn connect(path: &Path) -> Result<std::os::unix::net::UnixStream, HelperError> {
    if !path.exists() {
        return Err(HelperError::NotRunning);
    }
    std::os::unix::net::UnixStream::connect(path)
        .map_err(|error| HelperError::Refused(error.to_string()))
}

#[cfg(not(unix))]
fn connect(_path: &Path) -> Result<std::os::unix::net::UnixStream, HelperError> {
    Err(HelperError::Refused(
        "the local socket is not supported on this system yet".to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_socket_says_horus_is_not_running() {
        let dir = tempfile::tempdir().unwrap();
        let client = DoorClient::new(dir.path(), "horus_x".into());
        // On non-Unix the message is the clear "not supported" one instead.
        let error = client.tools_list().unwrap_err();
        match error {
            HelperError::NotRunning => {
                assert!(error.message().contains("Horus is not running"));
                assert_eq!(error.code(), "unavailable");
            }
            other => assert!(other.message().contains("not supported")),
        }
    }
}
