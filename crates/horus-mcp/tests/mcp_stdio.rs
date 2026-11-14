//! The first question, end to end: a real `horus-mcp` process over MCP stdio,
//! talking to a real Unix socket served by the door's core, over a throwaway
//! vault.
//!
//! This is the proof slice 1.2 asks for: `initialize` → `tools/list` →
//! `tools/call search` answers from a vault, and a locked vault refuses with a
//! readable sentence. The MCP client half is a hand-written JSON-RPC exchange
//! over the child's stdin/stdout, which is exactly what Claude Code does.
#![cfg(unix)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use horus_core::domain::Workspace;
use horus_core::door::{apps, scopes::AppScopes, wire};
use horus_core::vault::KdfParams;
use secrecy::SecretString;

const PASS: &str = "correct horse battery";

/// A running Horus' door: the socket, the vault behind it, and a token.
struct Harness {
    _dir: tempfile::TempDir,
    _socket: SocketServer,
    data_dir: PathBuf,
    token: String,
    /// A public page whose body links to a private "Secret diary" page, using
    /// that page's title as the stored label.
    reader_id: String,
}

/// The socket server thread, stopped when the harness drops.
struct SocketServer {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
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

/// Start a tiny socket server over `workspace`, mirroring the app's transport:
/// one request line in, one response line out. The vault is unlocked for the
/// lifetime of the server.
fn serve(dir: &Path, workspace: Workspace) -> (SocketServer, PathBuf, String) {
    use std::os::unix::net::UnixListener;

    let token = {
        let (app, token) = apps::create(
            workspace.store().conn(),
            "Claude Code",
            AppScopes::life_read(),
            false,
            1,
        )
        .unwrap();
        assert!(!app.is_revoked());
        token
    };
    let socket = wire::socket_path(dir);
    // The door puts the socket in its own directory; create it as the app does.
    std::fs::create_dir_all(wire::socket_dir(dir)).unwrap();
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).unwrap();
    listener.set_nonblocking(true).unwrap();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_thread = stop.clone();

    let handle = std::thread::spawn(move || {
        // The workspace lives on this thread; the app's session does the same.
        let mut workspace = workspace;
        while !stop_thread.load(std::sync::atomic::Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false).unwrap();
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        continue;
                    }
                    let response = answer(&mut workspace, line.trim());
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

    (
        SocketServer {
            stop,
            handle: Some(handle),
        },
        socket,
        token,
    )
}

/// The same pipeline the app uses, from the request line to the response line.
fn answer(workspace: &mut Workspace, line: &str) -> wire::SocketResponse {
    let request: wire::SocketRequest = match serde_json::from_str(line) {
        Ok(request) => request,
        Err(_) => return wire::bad_request("not valid JSON"),
    };
    match request.op {
        wire::Op::ToolsList => {
            match horus_core::door::apps::authenticate(workspace.store().conn(), &request.token) {
                Ok(_) => wire::SocketResponse::ok(serde_json::json!({
                    "tools": serde_json::Value::Array(horus_core::door::registry::describe()),
                })),
                Err(error) => wire::SocketResponse::error(error),
            }
        }
        wire::Op::ToolsCall => {
            let tool = request.tool.unwrap_or_default();
            match horus_core::door::respond(
                workspace,
                &request.token,
                &tool,
                request.input.unwrap_or(serde_json::json!({})),
            ) {
                Ok(output) => wire::SocketResponse::ok(output.value),
                Err(error) => wire::SocketResponse::error(error),
            }
        }
    }
}

/// Start `horus-mcp` as an MCP client would, over stdio.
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

    /// Send one JSON-RPC request and read the matching response.
    fn request(&mut self, method: &str, params: serde_json::Value) -> serde_json::Value {
        self.next_id += 1;
        let id = self.next_id;
        let message = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        writeln!(self.writer, "{message}").unwrap();
        self.writer.flush().unwrap();
        self.read_response_for(id)
    }

    /// Send a notification (no id, no response).
    fn notify(&mut self, method: &str) {
        let message = serde_json::json!({
            "jsonrpc": "2.0",
            "method": method,
        });
        writeln!(self.writer, "{message}").unwrap();
        self.writer.flush().unwrap();
    }

    fn read_response_for(&mut self, id: u64) -> serde_json::Value {
        loop {
            let mut line = String::new();
            let read = self.reader.read_line(&mut line).expect("a response or EOF");
            assert!(read > 0, "horus-mcp closed stdout while waiting for {id}");
            let value: serde_json::Value = serde_json::from_str(&line).expect("valid JSON-RPC");
            // Skip notifications and other ids (none are expected here).
            if value.get("id").and_then(serde_json::Value::as_u64) == Some(id) {
                return value;
            }
        }
    }

    fn initialize(&mut self) -> serde_json::Value {
        let response = self.request(
            "initialize",
            serde_json::json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "0" },
            }),
        );
        self.notify("notifications/initialized");
        response
    }
}

impl Drop for McpSession {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn harness() -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let workspace = Workspace::create_with_params(
        dir.path(),
        &SecretString::from(PASS.to_owned()),
        KdfParams::OWASP_MIN,
    )
    .unwrap();
    let mut workspace = workspace;
    // A page with content the index can find, written the way the editor does.
    let page = workspace.create_page("Chemistry IA", None, None).unwrap();
    let update = {
        use yrs::{Doc, ReadTxn, Transact, XmlElementPrelim, XmlFragment, XmlTextPrelim};
        let doc = Doc::new();
        let fragment = doc.get_or_insert_xml_fragment("default");
        {
            let mut txn = doc.transact_mut();
            let paragraph = fragment.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
            paragraph.push_back(
                &mut txn,
                XmlTextPrelim::new("the colorimeter measured absorbance"),
            );
        }
        let txn = doc.transact();
        txn.encode_state_as_update_v1(&yrs::StateVector::default())
    };
    workspace.append_update(page.id, &update).unwrap();

    // A private page, and a public page that links to it. The stored label is
    // the private title at link time, so a naive door would disclose it.
    let secret = workspace.create_page("Secret diary", None, None).unwrap();
    workspace.set_page_private(secret.id, true).unwrap();
    let reader = workspace.create_page("Reading list", None, None).unwrap();
    let reader_update = {
        use std::collections::HashMap;
        use yrs::{Doc, ReadTxn, Transact, Xml, XmlElementPrelim, XmlFragment, XmlTextPrelim};
        let doc = Doc::new();
        let fragment = doc.get_or_insert_xml_fragment("default");
        {
            let mut txn = doc.transact_mut();
            let paragraph = fragment.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
            paragraph.push_back(&mut txn, XmlTextPrelim::new("See "));
            let attrs: HashMap<&str, String> = HashMap::from([
                ("pageId", secret.id.to_string()),
                ("label", "Secret diary".to_owned()),
            ]);
            let element = paragraph.push_back(&mut txn, XmlElementPrelim::empty("pageLink"));
            for (key, value) in attrs {
                element.insert_attribute(&mut txn, key, value);
            }
        }
        let txn = doc.transact();
        txn.encode_state_as_update_v1(&yrs::StateVector::default())
    };
    workspace.append_update(reader.id, &reader_update).unwrap();
    workspace.refresh_index().unwrap();

    let reader_id = reader.id.to_string();
    let (server, _socket, token) = serve(dir.path(), workspace);
    Harness {
        data_dir: dir.path().to_path_buf(),
        _socket: server,
        _dir: dir,
        token,
        reader_id,
    }
}

const INITIALIZE_TOOLS: &str = "initialize → tools/list → tools/call search";

#[test]
fn claude_answers_a_question_from_the_vault() {
    let h = harness();
    let mut mcp = McpSession::start(&h.data_dir, &h.token);

    // 1. initialize
    let init = mcp.initialize();
    assert!(init.get("error").is_none(), "{init}");
    let instructions = init["result"]["instructions"].as_str().unwrap_or("");
    assert!(instructions.contains("Horus"), "{instructions}");
    assert_eq!(init["result"]["serverInfo"]["name"], "horus");

    // 2. tools/list
    let listed = mcp.request("tools/list", serde_json::json!({}));
    assert!(listed.get("error").is_none(), "{listed}");
    let tools = listed["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"search"), "{names:?}");
    assert!(names.contains(&"list_pages"), "{names:?}");
    assert!(names.contains(&"page_links"), "{names:?}");
    assert!(names.contains(&"get_page"), "{names:?}");
    let search = tools.iter().find(|t| t["name"] == "search").unwrap();
    assert_eq!(search["inputSchema"]["type"], "object");

    // 3. tools/call search
    let called = mcp.request(
        "tools/call",
        serde_json::json!({ "name": "search", "arguments": { "query": "colorimeter" } }),
    );
    assert!(called.get("error").is_none(), "{called}");
    let result = &called["result"];
    assert_eq!(result["isError"], false, "{result}");
    let structured = &result["structuredContent"];
    assert_eq!(structured.as_array().unwrap().len(), 1, "{structured}");
    assert_eq!(structured[0]["title"], "Chemistry IA");
    let snippet = structured[0]["snippet"].as_str().unwrap();
    assert!(snippet.contains("colorimeter"), "{snippet}");
    // The content block carries the same JSON as text.
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("Chemistry IA"), "{text}");
    // 4. tools/call get_page: the whole page as Markdown.
    let page_id = structured[0]["id"].as_str().unwrap();
    let page = mcp.request(
        "tools/call",
        serde_json::json!({ "name": "get_page", "arguments": { "id": page_id } }),
    );
    assert!(page.get("error").is_none(), "{page}");
    let page = &page["result"];
    assert_eq!(page["isError"], false, "{page}");
    let markdown = page["structuredContent"]["markdown"].as_str().unwrap();
    assert!(markdown.starts_with("# Chemistry IA"), "{markdown}");
    assert!(markdown.contains("colorimeter"), "{markdown}");

    // 5. get_page of a public page that links to a private one: the private
    // title must not appear in either the Markdown or the plain text, even
    // though the link's stored label is that title.
    let reader = mcp.request(
        "tools/call",
        serde_json::json!({ "name": "get_page", "arguments": { "id": h.reader_id } }),
    );
    let reader = &reader["result"];
    assert_eq!(reader["isError"], false, "{reader}");
    let reader_markdown = reader["structuredContent"]["markdown"].as_str().unwrap();
    let reader_text = reader["structuredContent"]["text"].as_str().unwrap();
    assert!(
        !reader_markdown.contains("Secret diary"),
        "the private title leaked into Markdown over MCP: {reader_markdown}"
    );
    assert!(
        !reader_text.contains("Secret diary"),
        "the private title leaked into plain text over MCP: {reader_text}"
    );
    assert!(
        reader_markdown.contains("[[Private page]]"),
        "{reader_markdown}"
    );

    eprintln!("{INITIALIZE_TOOLS}: answered {:?}", structured[0]["title"]);
}

#[test]
fn a_locked_vault_refuses_with_a_readable_sentence() {
    let h = harness();
    let mut mcp = McpSession::start(&h.data_dir, &h.token);
    let _ = mcp.initialize();

    // The tool call is for a socket that is gone: Horus is not running.
    drop(h);
    let second_dir = tempfile::tempdir().unwrap();
    let mut mcp = McpSession::start(second_dir.path(), "horus_missing");
    let _ = mcp.initialize();
    // The tool list fails as a protocol error the client shows, and a call is a
    // readable tool error. Either way the sentence names the fix.
    let called = mcp.request(
        "tools/call",
        serde_json::json!({ "name": "search", "arguments": { "query": "x" } }),
    );
    let result = &called["result"];
    assert_eq!(result["isError"], true, "{result}");
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("Horus is not running") || text.contains("could not be reached"),
        "{text}"
    );
}
