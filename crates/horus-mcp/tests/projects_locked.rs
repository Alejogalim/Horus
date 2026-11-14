//! Projects through the real MCP stdio helper, with the vault LOCKED.
//!
//! This is the proof slice 2.3 asks for: while the vault is locked, a paired
//! agent still gets `list_projects` and `get_project` (and the graph and the
//! writes), while `search` and `get_page` keep answering `locked`. Revoking
//! the app while locked takes effect on the very next call.
#![cfg(unix)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use horus_core::door::service::{self, Backend};
use horus_core::door::{apps, scopes::AppScopes, wire, DoorResult, ToolOutput};
use horus_core::projects::{mirror, ProjectStore};
use serde_json::{json, Value};
use uuid::Uuid;

/// A door with no unlocked vault, backed by a plain project store and the
/// mirror of the pair of apps.
struct LockedProjects {
    store: Mutex<ProjectStore>,
}

impl LockedProjects {
    fn with<T>(&self, f: impl FnOnce(&mut ProjectStore) -> T) -> T {
        f(&mut self
            .store
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner))
    }
}

impl Backend for LockedProjects {
    fn is_unlocked(&self) -> bool {
        false
    }

    fn call(
        &self,
        _token: &str,
        _tool: &str,
        _input: Value,
        _kind: &'static str,
    ) -> Option<DoorResult<ToolOutput>> {
        None
    }

    fn described_tools(&self, token: &str) -> Option<DoorResult<Value>> {
        self.with(|store| {
            if mirror::mirror_row_count(store.conn()).ok()? == 0 {
                return None;
            }
            Some(mirror::authenticate(store.conn(), token).map(|_| service::projects_tools_json()))
        })
    }

    fn call_projects(
        &self,
        token: &str,
        tool: &str,
        input: Value,
        kind: &'static str,
    ) -> Option<DoorResult<ToolOutput>> {
        let changed = || {};
        Some(self.with(|store| {
            if mirror::mirror_row_count(store.conn()).unwrap_or(0) == 0 {
                return Err(horus_core::door::DoorError::locked());
            }
            horus_core::door::projects::respond(store, token, tool, input, kind, &changed, None)
        }))
    }

    fn active_app_count(&self) -> Option<i64> {
        self.with(|store| mirror::mirror_active_count(store.conn()).ok())
    }

    fn token_is_valid(&self, token: &str) -> bool {
        self.with(|store| mirror::authenticate(store.conn(), token).is_ok())
    }

    fn mirror_token_is_valid(&self, token: &str) -> bool {
        self.token_is_valid(token)
    }
}

struct SocketServer {
    stop: Arc<std::sync::atomic::AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for SocketServer {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Serve the door's socket protocol over `backend`, exactly as the app does.
fn serve(dir: &Path, backend: Arc<dyn Backend>) -> SocketServer {
    use std::os::unix::net::UnixListener;
    let socket = wire::socket_path(dir);
    std::fs::create_dir_all(wire::socket_dir(dir)).unwrap();
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).unwrap();
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_thread = stop.clone();
    let handle = std::thread::spawn(move || {
        while !stop_thread.load(std::sync::atomic::Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false).unwrap();
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        continue;
                    }
                    let request: wire::SocketRequest = match serde_json::from_str(line.trim()) {
                        Ok(request) => request,
                        Err(_) => continue,
                    };
                    let response = match request.op {
                        wire::Op::ToolsList => {
                            match service::tools_list(backend.as_ref(), &request.token) {
                                Ok(tools) => wire::SocketResponse::ok(json!({ "tools": tools })),
                                Err(error) => wire::SocketResponse::error(error),
                            }
                        }
                        wire::Op::ToolsCall => {
                            let tool = request.tool.unwrap_or_default();
                            match service::handle(
                                backend.as_ref(),
                                &request.token,
                                &tool,
                                request.input.unwrap_or_else(|| json!({})),
                            ) {
                                Ok(output) => wire::SocketResponse::ok(output.value),
                                Err(error) => wire::SocketResponse::error(error),
                            }
                        }
                    };
                    let mut text = serde_json::to_string(&response).unwrap();
                    text.push('\n');
                    let _ = stream.write_all(text.as_bytes());
                    let _ = stream.flush();
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(_) => break,
            }
        }
    });
    SocketServer {
        stop,
        handle: Some(handle),
    }
}

struct McpSession {
    child: Child,
    writer: std::process::ChildStdin,
    reader: BufReader<std::process::ChildStdout>,
    next_id: u64,
}

impl McpSession {
    fn start(data_dir: &Path, token: &str) -> Self {
        let helper = env!("CARGO_BIN_EXE_horus-mcp");
        let mut child = Command::new(helper)
            .arg("--token")
            .arg(token)
            .arg("--data-dir")
            .arg(data_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("horus-mcp starts");
        let writer = child.stdin.take().unwrap();
        let reader = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            writer,
            reader,
            next_id: 0,
        }
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        let message = json!({
            "jsonrpc": "2.0", "id": id, "method": method, "params": params,
        });
        writeln!(self.writer, "{message}").unwrap();
        self.writer.flush().unwrap();
        loop {
            let mut line = String::new();
            let read = self.reader.read_line(&mut line).expect("a response or EOF");
            assert!(read > 0, "horus-mcp closed stdout while waiting for {id}");
            let value: Value = serde_json::from_str(&line).expect("valid JSON-RPC");
            if value.get("id").and_then(Value::as_u64) == Some(id) {
                return value;
            }
        }
    }

    fn initialize(&mut self) -> Value {
        let response = self.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "0" },
            }),
        );
        self.next_id += 1;
        let notification = json!({
            "jsonrpc": "2.0", "method": "notifications/initialized",
        });
        writeln!(self.writer, "{notification}").unwrap();
        self.writer.flush().unwrap();
        response
    }
}

impl Drop for McpSession {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Harness {
    _dir: tempfile::TempDir,
    _code: tempfile::TempDir,
    _socket: SocketServer,
    backend: Arc<LockedProjects>,
    data_dir: PathBuf,
    token: String,
    project_id: Uuid,
    app_id: Uuid,
}

fn harness() -> Harness {
    let data = tempfile::tempdir().unwrap();
    let code = tempfile::tempdir().unwrap();
    let folder = code.path().join("Thesis");
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::write(folder.join("README.md"), "# Thesis\n\nA small project.").unwrap();
    std::fs::write(folder.join("src/main.rs"), "fn main() {}").unwrap();

    let mut store = ProjectStore::open(data.path()).unwrap();
    let project = store.add_project(&folder).unwrap();
    // Pairing happens while the vault is unlocked in real life; the test writes
    // the same mirror row directly and never opens a vault.
    let token = "horus_locked_projects_token_0123456789".to_owned();
    let app_id = Uuid::now_v7();
    let scopes = AppScopes {
        sections: std::collections::BTreeSet::from([
            horus_core::door::scopes::PROJECTS_READ.to_owned(),
            horus_core::door::scopes::PROJECTS_WRITE.to_owned(),
        ]),
        ..Default::default()
    };
    // Build the mirror row with the token's real hash, as pairing does.
    let hash = apps::token_digest(&token);
    store
        .conn()
        .execute(
            "INSERT INTO apps (id, name, token_hash, token_hint, scopes, cloud_allowed, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, 1)",
            rusqlite::params![
                app_id.to_string(),
                "Claude Code",
                &hash[..],
                "horus_locked",
                scopes.to_json()
            ],
        )
        .unwrap();
    drop(store);

    let backend = Arc::new(LockedProjects {
        store: Mutex::new(ProjectStore::open(data.path()).unwrap()),
    });
    let shared: Arc<dyn Backend> = backend.clone();
    let socket = serve(data.path(), shared);
    Harness {
        data_dir: data.path().to_path_buf(),
        _dir: data,
        _code: code,
        _socket: socket,
        backend,
        token,
        project_id: project.id,
        app_id,
    }
}

fn call_tool(mcp: &mut McpSession, name: &str, arguments: Value) -> Value {
    let response = mcp.request(
        "tools/call",
        json!({ "name": name, "arguments": arguments }),
    );
    response["result"].clone()
}

#[test]
fn projects_answer_while_locked_and_everything_else_refuses() {
    let h = harness();
    let mut mcp = McpSession::start(&h.data_dir, &h.token);
    let _ = mcp.initialize();

    // tools/list while locked: the Projects tools only.
    let listed = mcp.request("tools/list", json!({}));
    let tools = listed["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"list_projects"), "{names:?}");
    assert!(names.contains(&"project_graph"), "{names:?}");
    assert!(!names.contains(&"search"), "{names:?}");

    // list_projects answers with the card data.
    let projects = call_tool(&mut mcp, "list_projects", json!({}));
    assert_eq!(projects["isError"], false, "{projects}");
    let cards = &projects["structuredContent"];
    assert_eq!(cards[0]["name"], "Thesis", "{cards}");
    assert!(cards[0]["readme"]["excerpt"]
        .as_str()
        .unwrap()
        .contains("A small project"));

    // get_project answers too.
    let project = call_tool(
        &mut mcp,
        "get_project",
        json!({ "id": h.project_id.to_string() }),
    );
    assert_eq!(project["isError"], false, "{project}");
    assert_eq!(project["structuredContent"]["name"], "Thesis");

    // Everything else keeps refusing, with the one readable sentence.
    for (name, arguments) in [
        ("search", json!({ "query": "anything" })),
        ("get_page", json!({ "id": Uuid::now_v7().to_string() })),
        ("list_pages", json!({})),
    ] {
        let refused = call_tool(&mut mcp, name, arguments);
        assert_eq!(refused["isError"], true, "{name}: {refused}");
        let text = refused["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("Horus is locked"), "{name}: {text}");
    }

    // A write works while locked and shows up in the graph immediately.
    let note = call_tool(
        &mut mcp,
        "add_project_note",
        json!({
            "project": h.project_id.to_string(),
            "markdown": "# Auth lives in session.rs"
        }),
    );
    assert_eq!(note["isError"], false, "{note}");
    let graph = call_tool(
        &mut mcp,
        "project_graph",
        json!({ "id": h.project_id.to_string() }),
    );
    assert_eq!(graph["isError"], false, "{graph}");
    let text = graph["structuredContent"].to_string();
    assert!(text.contains("n:"), "the new note is in the graph: {text}");
    assert!(text.contains("f:"));

    // Revoking while locked takes effect on the very next call.
    h.backend.with(|store| {
        store
            .conn()
            .execute(
                "UPDATE apps SET revoked_at = 1 WHERE id = ?1",
                [h.app_id.to_string()],
            )
            .unwrap();
    });
    let after = call_tool(&mut mcp, "list_projects", json!({}));
    assert_eq!(after["isError"], true, "{after}");
    let text = after["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("not valid") || text.contains("locked"),
        "{text}"
    );
}
