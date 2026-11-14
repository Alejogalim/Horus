//! The wire protocol between the running Horus and the door's two transports.
//!
//! The socket speaks newline-delimited JSON: one request object per line, one
//! response object per line, and the connection stays open for more. That keeps
//! it testable with `printf … | nc -U`, which is why it is documented in
//! `docs/API.md` next to the HTTP API.
//!
//! Request:
//!
//! ```json
//! {"token":"horus_…","op":"tools/list"}
//! {"token":"horus_…","op":"tools/call","tool":"search","input":{"query":"chem"}}
//! ```
//!
//! Response, either shape:
//!
//! ```json
//! {"ok":true,"result":[…]}
//! {"ok":false,"error":{"code":"locked","message":"Horus is locked. Unlock Horus, then try again."}}
//! ```
//!
//! The same error shape is what HTTP sends, so a client handles one contract.

use serde::{Deserialize, Serialize};

/// The subdirectory of the data dir that holds the socket. It is its own
/// directory so it can be mode 0700 without touching the data dir, which may be
/// shared (a throwaway `HORUS_DATA_DIR`, or a folder the owner also uses).
pub const SOCKET_DIR: &str = "door";
/// The socket's file name inside [`SOCKET_DIR`]. The app creates the directory
/// 0700 and the socket 0600, so only the owner's own processes can open it.
pub const SOCKET_FILE: &str = "door.sock";
/// The file holding the HTTP port the running app picked.
pub const HTTP_PORT_FILE: &str = "door-port";
/// The port number the HTTP server binds, when it is configured to a fixed one.
pub const HTTP_FIXED_PORT_ENV: &str = "HORUS_DOOR_PORT";
/// Largest request line accepted, so a rogue client cannot exhaust memory.
pub const MAX_REQUEST_BYTES: usize = 1024 * 1024;
/// The protocol version, which the door reports on connect.
pub const PROTOCOL_VERSION: u32 = 1;

/// One request over the socket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SocketRequest {
    pub token: String,
    pub op: Op,
    /// The tool name, for [`Op::ToolsCall`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// The tool's arguments, for [`Op::ToolsCall`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    /// The tool list, as MCP's `tools/list` needs it.
    #[serde(rename = "tools/list")]
    ToolsList,
    /// Run one tool.
    #[serde(rename = "tools/call", alias = "tools_call")]
    ToolsCall,
}

/// One response over the socket.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SocketResponse {
    Ok { ok: bool, result: serde_json::Value },
    Err { ok: bool, error: ErrorBody },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub code: String,
    pub message: String,
}

impl SocketResponse {
    pub fn ok(result: serde_json::Value) -> Self {
        SocketResponse::Ok { ok: true, result }
    }

    pub fn error(error: super::DoorError) -> Self {
        SocketResponse::Err {
            ok: false,
            error: ErrorBody {
                code: error.code.as_str().to_owned(),
                message: error.message,
            },
        }
    }
}

/// A line that is not valid JSON, or not a request, gets this answer.
pub fn bad_request(message: impl Into<String>) -> SocketResponse {
    SocketResponse::error(super::DoorError::invalid_input(message))
}

/// The directory that holds the socket, created mode 0700 by the app.
pub fn socket_dir(data_dir: &std::path::Path) -> std::path::PathBuf {
    data_dir.join(SOCKET_DIR)
}

/// The path the helper connects to: `<data>/door/door.sock`.
pub fn socket_path(data_dir: &std::path::Path) -> std::path::PathBuf {
    socket_dir(data_dir).join(SOCKET_FILE)
}

pub fn http_port_path(data_dir: &std::path::Path) -> std::path::PathBuf {
    data_dir.join(HTTP_PORT_FILE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tools_list_request_round_trips() {
        let line = r#"{"token":"horus_a","op":"tools/list"}"#;
        let request: SocketRequest = serde_json::from_str(line).unwrap();
        assert_eq!(request.op, Op::ToolsList);
        assert_eq!(request.token, "horus_a");
        assert!(request.tool.is_none());
    }

    #[test]
    fn a_tools_call_request_carries_the_tool_and_input() {
        let line =
            r#"{"token":"horus_a","op":"tools_call","tool":"search","input":{"query":"chem"}}"#;
        let request: SocketRequest = serde_json::from_str(line).unwrap();
        assert_eq!(request.op, Op::ToolsCall);
        assert_eq!(request.tool.as_deref(), Some("search"));
        assert_eq!(request.input.unwrap()["query"], "chem");
    }

    #[test]
    fn responses_have_the_documented_shapes() {
        let ok = SocketResponse::ok(serde_json::json!([]));
        assert_eq!(
            serde_json::to_string(&ok).unwrap(),
            r#"{"ok":true,"result":[]}"#
        );
        let error = SocketResponse::error(super::super::DoorError::locked());
        let text = serde_json::to_string(&error).unwrap();
        assert!(text.contains(r#""code":"locked""#), "{text}");
        assert!(text.contains("Horus is locked"), "{text}");
    }
}
