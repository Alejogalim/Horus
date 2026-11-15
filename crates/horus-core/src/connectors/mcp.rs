//! A small MCP client over stdio. Horus only needs initialize, tools/call and
//! to read structuredContent, so this deliberately does not depend on an MCP
//! crate.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::{Error, Result};

const PROTOCOL_VERSION: &str = "2025-06-18";
const STDERR_TAIL_BYTES: usize = 8 * 1024;

/// One live connector process. Dropping it kills the child.
pub struct McpClient {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<std::io::Result<String>>,
    stderr: Arc<Mutex<String>>,
    next_id: u64,
}

impl McpClient {
    pub fn spawn(python: &Path, entry: &Path, envs: &[(&str, &Path)]) -> Result<Self> {
        let working_dir = entry
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut command = Command::new(python);
        command
            .arg("-u")
            .arg(entry)
            .current_dir(working_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (key, value) in envs {
            command.env(key, value);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command
            .spawn()
            .map_err(|e| Error::Connector(format!("could not start Python: {e}")))?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| Error::Connector("connector stdin unavailable".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| Error::Connector("connector stdout unavailable".into()))?;

        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });

        let stderr = Arc::new(Mutex::new(String::new()));
        if let Some(pipe) = child.stderr.take() {
            let tail = Arc::clone(&stderr);
            std::thread::spawn(move || {
                for line in BufReader::new(pipe).lines() {
                    let Ok(line) = line else { break };
                    let Ok(mut text) = tail.lock() else { break };
                    text.push_str(&line);
                    text.push('\n');
                    let excess = text.len().saturating_sub(STDERR_TAIL_BYTES);
                    if excess > 0 {
                        let cut = text
                            .char_indices()
                            .find(|(index, _)| *index >= excess)
                            .map(|(index, _)| index)
                            .unwrap_or(text.len());
                        text.drain(..cut);
                    }
                }
            });
        }

        Ok(Self {
            child,
            stdin,
            lines,
            stderr,
            next_id: 1,
        })
    }

    pub fn initialize(&mut self) -> Result<()> {
        self.request(
            "initialize",
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": {
                    "name": "Horus",
                    "version": env!("CARGO_PKG_VERSION"),
                },
            }),
            Duration::from_secs(30),
        )?;
        self.notify("notifications/initialized", json!({}))
    }

    pub fn call_tool(&mut self, name: &str, arguments: Value, timeout: Duration) -> Result<Value> {
        let result = self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
            timeout,
        )?;

        if result
            .get("isError")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            let text = result
                .pointer("/content/0/text")
                .and_then(Value::as_str)
                .unwrap_or("tool call failed");
            return Err(Error::Connector(format!("{name}: {text}")));
        }

        if let Some(structured) = result.get("structuredContent") {
            if !structured.is_null() {
                return Ok(structured.clone());
            }
        }
        if let Some(text) = result.pointer("/content/0/text").and_then(Value::as_str) {
            return serde_json::from_str(text).map_err(|_| {
                Error::Connector(format!("{name}: connector returned non-JSON text"))
            });
        }
        Err(Error::Connector(format!(
            "{name}: connector returned no structured content"
        )))
    }

    /// Last bytes the connector wrote to stderr, for user-facing diagnostics.
    pub fn stderr_tail(&self) -> String {
        self.stderr
            .lock()
            .map(|text| text.clone())
            .unwrap_or_default()
    }

    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn notify(&mut self, method: &str, params: Value) -> Result<()> {
        self.write_line(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        }))
    }

    fn request(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value> {
        let id = self.next_id;
        self.next_id += 1;
        self.write_line(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }))?;

        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.kill();
                return Err(self.timeout(method));
            }
            match self.lines.recv_timeout(remaining) {
                Ok(Ok(line)) => {
                    let line = line.trim();
                    if line.is_empty() {
                        continue;
                    }
                    let Ok(value) = serde_json::from_str::<Value>(line) else {
                        self.kill();
                        return Err(Error::Connector(format!(
                            "{method}: connector wrote non-JSON to stdout"
                        )));
                    };
                    if value.get("id").and_then(Value::as_u64) != Some(id) {
                        // A notification or another request; not ours.
                        continue;
                    }
                    if let Some(error) = value.get("error") {
                        let message = error
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("unknown MCP error");
                        return Err(Error::Connector(format!("{method}: {message}")));
                    }
                    return Ok(value.get("result").cloned().unwrap_or(Value::Null));
                }
                Ok(Err(e)) => {
                    return Err(Error::Connector(format!(
                        "{method}: could not read stdout: {e}"
                    )));
                }
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(self.timeout(method));
                }
            }
        }
    }

    fn write_line(&mut self, message: &Value) -> Result<()> {
        let text = serde_json::to_string(message)
            .map_err(|e| Error::Connector(format!("could not encode a request: {e}")))?;
        self.stdin
            .write_all(text.as_bytes())
            .and_then(|_| self.stdin.write_all(b"\n"))
            .and_then(|_| self.stdin.flush())
            .map_err(|e| Error::Connector(format!("could not write to connector: {e}")))
    }

    fn timeout(&self, method: &str) -> Error {
        let tail = self.stderr_tail();
        let tail = tail.trim();
        if tail.is_empty() {
            Error::Connector(format!("{method}: the connector did not answer in time"))
        } else {
            Error::Connector(format!(
                "{method}: the connector did not answer in time: {tail}"
            ))
        }
    }

    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connectors::ConnectorPaths;
    use serde_json::json;
    use std::path::Path;

    #[test]
    #[ignore = "needs the local Python connector and its venv"]
    fn speaks_mcp_to_the_fixture_connector() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../connectors/vklass");
        let paths = ConnectorPaths::resolve(&dir);
        assert!(
            paths.available(),
            "connector not installed at {}",
            dir.display()
        );

        let mut client = McpClient::spawn(&paths.python, &paths.entry, &[]).unwrap();
        client.initialize().unwrap();

        let describe = client
            .call_tool("describe", json!({}), Duration::from_secs(30))
            .unwrap();
        assert_eq!(describe["id"], "vklass");
        assert_eq!(describe["persistent"], true);

        client
            .call_tool(
                "configure",
                json!({ "settings": { "fixtures": "1" }, "secrets": {} }),
                Duration::from_secs(30),
            )
            .unwrap();

        let output = client
            .call_tool(
                "list_events",
                json!({ "from": "2026-11-06", "to": "2026-12-13" }),
                Duration::from_secs(30),
            )
            .unwrap();
        assert_eq!(output["events"].as_array().unwrap().len(), 4);
        assert_eq!(output["covered"]["from"], "2026-11-06");
    }
}
