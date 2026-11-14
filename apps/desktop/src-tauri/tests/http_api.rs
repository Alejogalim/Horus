//! The local HTTP API, end to end: a real loopback server over a throwaway
//! vault, called with plain HTTP as `curl` would.
//!
//! Proves slice 1.5: `GET /v1/search?q=`, `GET /v1/pages`,
//! `GET /v1/pages/{id}/links` and `POST /v1/tools/<name>` answer with a token,
//! refuse without one, and rate-limit with `Retry-After` when flooded.

use horus_core::domain::Workspace;
use horus_core::door::service::{self, Backend};
use horus_core::door::{apps, scopes::AppScopes, DoorResult, ToolOutput};
use horus_core::projects::{mirror, ProjectStore};
use horus_core::vault::KdfParams;
use secrecy::SecretString;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

/// A backend over one workspace, the way the app's session works.
struct Vault {
    /// Keeps the throwaway data folder alive: document blobs are files beside
    /// the vault and are read by path.
    _data_dir: tempfile::TempDir,
    workspace: Mutex<Option<Workspace>>,
    token: String,
    page_id: String,
    /// A public page that links to a private "Secret diary" page.
    reader_id: String,
    /// A Books collection with one entry, for the collection endpoints.
    collection_id: String,
    /// One PDF in Documents, for the document endpoints.
    document_id: String,
}

impl Backend for Vault {
    fn is_unlocked(&self) -> bool {
        self.workspace
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
    }

    fn call(
        &self,
        token: &str,
        tool: &str,
        input: Value,
        kind: &'static str,
    ) -> Option<DoorResult<ToolOutput>> {
        let mut guard = self
            .workspace
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard
            .as_mut()
            .map(|ws| horus_core::door::respond_logged(ws, token, tool, input, kind))
    }

    fn described_tools(&self, token: &str) -> Option<DoorResult<Value>> {
        let guard = self
            .workspace
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.as_ref().map(|ws| {
            apps::authenticate(ws.store().conn(), token)
                .map(|_| Value::Array(horus_core::door::registry::describe()))
        })
    }

    fn active_app_count(&self) -> Option<i64> {
        let guard = self
            .workspace
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard
            .as_ref()
            .map(|ws| apps::active_count(ws.store().conn()).unwrap_or(0))
    }

    fn token_is_valid(&self, token: &str) -> bool {
        let guard = self
            .workspace
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard
            .as_ref()
            .is_some_and(|ws| apps::authenticate(ws.store().conn(), token).is_ok())
    }
}

/// A reply from the server.
struct Reply {
    status: u16,
    body: String,
    retry_after: Option<String>,
}

struct HttpServer {
    port: u16,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Serve the routes the app serves, with the same `service` pipeline.
fn serve(vault: Arc<dyn Backend>) -> HttpServer {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = stop.clone();
    let limiter = Arc::new(Mutex::new(RateTicker::new()));
    let handle = std::thread::spawn(move || {
        while !stop_thread.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, _)) => handle_connection(stream, vault.as_ref(), &limiter),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });
    HttpServer {
        port,
        stop,
        handle: Some(handle),
    }
}

/// A tiny stand-in for the app's token bucket: after `BURST` calls, refuse with
/// `Retry-After`, so the test checks the shape rather than the timing.
struct RateTicker {
    calls: u16,
    burst: u16,
}

impl RateTicker {
    fn new() -> Self {
        Self { calls: 0, burst: 9 }
    }

    fn charge(&mut self) -> bool {
        self.calls += 1;
        self.calls > self.burst
    }
}

fn handle_connection(mut stream: TcpStream, vault: &dyn Backend, limiter: &Mutex<RateTicker>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
        return;
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_owned();
    let url = parts.next().unwrap_or("/").to_owned();

    // Read the headers; keep the Authorization and Content-Length.
    let mut token = None;
    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(value) = line.strip_prefix("Authorization: Bearer ") {
            token = Some(value.trim().to_owned());
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            content_length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body).ok();
    }

    let (path, query) = url.split_once('?').unwrap_or((url.as_str(), ""));
    let reply = route(
        method.as_str(),
        path,
        query,
        token.as_deref(),
        &body,
        vault,
        limiter,
    );
    let status_text = match reply.status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        423 => "Locked",
        429 => "Too Many Requests",
        _ => "Internal Server Error",
    };
    let mut head = format!(
        "HTTP/1.1 {} {status_text}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        reply.status,
        reply.body.len()
    );
    if let Some(retry) = reply.retry_after {
        head.push_str(&format!("Retry-After: {retry}\r\n"));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(reply.body.as_bytes());
    let _ = stream.flush();
}

fn route(
    method: &str,
    path: &str,
    query: &str,
    token: Option<&str>,
    body: &[u8],
    vault: &dyn Backend,
    limiter: &Mutex<RateTicker>,
) -> Reply {
    // Health and the public tool list need no token, as in the app.
    if method == "GET" && path == "/v1/health" {
        return Reply {
            status: 200,
            body: json!({ "ok": true, "locked": !vault.is_unlocked() }).to_string(),
            retry_after: None,
        };
    }
    let Some(token) = token else {
        return error_reply(&horus_core::door::DoorError::unauthorized());
    };
    {
        let mut ticker = limiter.lock().unwrap();
        if ticker.charge() {
            return error_reply(&horus_core::door::DoorError::rate_limited(2));
        }
    }

    // Tool calls by name.
    if method == "POST" && path.starts_with("/v1/tools/") {
        let name = path.trim_start_matches("/v1/tools/");
        let input = if body.is_empty() {
            json!({})
        } else {
            serde_json::from_slice(body).unwrap_or_else(|_| json!({}))
        };
        return match service::handle(vault, token, name, input) {
            Ok(output) => ok_reply(output.value),
            Err(error) => error_reply(&error),
        };
    }

    // The friendly routes, built from the registry's declarations.
    for route in horus_core::door::registry::routes() {
        if route.method.as_str() != method {
            continue;
        }
        let Some(params) = match_template(route.path, path) else {
            continue;
        };
        let mut input = serde_json::Map::new();
        for (name, value) in params {
            input.insert(name, Value::String(value));
        }
        for (key, value) in parse_query(query) {
            let target = route
                .query_aliases
                .iter()
                .find(|(alias, _)| *alias == key)
                .map(|(_, target)| *target)
                .unwrap_or(key.as_str());
            input.insert(target.to_owned(), Value::String(value));
        }
        // A friendly POST route takes a JSON body, as the app's transport does.
        if method == "POST" && !body.is_empty() {
            if let Ok(Value::Object(values)) = serde_json::from_slice::<Value>(body) {
                input.extend(values);
            }
        }
        return match service::handle_resource(vault, token, route.tool, Value::Object(input)) {
            Ok(output) => ok_reply(output.value),
            Err(error) => error_reply(&error),
        };
    }
    error_reply(&horus_core::door::DoorError::not_found(format!(
        "there is no route {method} {path}"
    )))
}

fn match_template(template: &str, path: &str) -> Option<Vec<(String, String)>> {
    // The registry declares paths relative to `/v1`, as the app's transport does.
    let path = path.strip_prefix("/v1").unwrap_or(path);
    let wanted: Vec<&str> = template.split('/').filter(|s| !s.is_empty()).collect();
    let actual: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if wanted.len() != actual.len() {
        return None;
    }
    let mut params = Vec::new();
    for (want, got) in wanted.iter().zip(&actual) {
        if let Some(name) = want.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
            params.push((name.to_owned(), (*got).to_owned()));
        } else if want != got {
            return None;
        }
    }
    Some(params)
}

fn parse_query(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((key, value)) => (key.to_owned(), value.replace('+', " ")),
            None => (pair.to_owned(), String::new()),
        })
        .collect()
}

fn ok_reply(value: Value) -> Reply {
    Reply {
        status: 200,
        body: value.to_string(),
        retry_after: None,
    }
}

fn error_reply(error: &horus_core::door::DoorError) -> Reply {
    Reply {
        status: error.http_status(),
        body: error.to_json().to_string(),
        retry_after: error.retry_after.map(|seconds| seconds.to_string()),
    }
}

fn call(port: u16, method: &str, url: &str, token: Option<&str>, body: Option<&str>) -> Reply {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let body = body.unwrap_or("");
    let mut request = format!("{method} {url} HTTP/1.1\r\nHost: 127.0.0.1\r\n");
    if let Some(token) = token {
        request.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    request.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));
    request.push_str(body);
    stream.write_all(request.as_bytes()).unwrap();

    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader.read_line(&mut status_line).unwrap();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap();
    let mut retry_after = None;
    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(value) = line.strip_prefix("Retry-After: ") {
            retry_after = Some(value.to_owned());
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            content_length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0u8; content_length];
    reader.read_exact(&mut body).ok();
    Reply {
        status,
        body: String::from_utf8_lossy(&body).into_owned(),
        retry_after,
    }
}

fn vault_and_server() -> (HttpServer, Arc<Vault>) {
    let dir = tempfile::tempdir().unwrap();
    let mut workspace = Workspace::create_with_params(
        dir.path(),
        &SecretString::from("correct horse battery".to_owned()),
        KdfParams::OWASP_MIN,
    )
    .unwrap();
    let page = workspace.create_page("Chemistry IA", None, None).unwrap();
    let (token, page_id, reader_id, collection_id, document_id) = {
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
        let books = workspace
            .create_collection("Books", None, None, false)
            .unwrap();
        let author = workspace
            .create_field(
                books.id,
                "Author",
                horus_core::domain::FieldType::Text,
                horus_core::domain::FieldOptions::default(),
                None,
            )
            .unwrap();
        let pdf = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../fixtures/documents/sample.pdf");
        let document = workspace.import_path(&pdf, None).unwrap();
        let entry = workspace.create_entry(books.id, "Dune").unwrap();
        workspace
            .set_entry_value(entry.id, author.id, "Frank Herbert".into())
            .unwrap();
        let (_, token) = apps::create(
            workspace.store().conn(),
            "curl",
            AppScopes {
                sections: std::collections::BTreeSet::from([
                    horus_core::door::scopes::LIFE_READ.to_owned(),
                    horus_core::door::scopes::LIFE_INBOX.to_owned(),
                    horus_core::door::scopes::COLLECTIONS_READ.to_owned(),
                    horus_core::door::scopes::DOCUMENTS_READ.to_owned(),
                ]),
                ..Default::default()
            },
            false,
            1,
        )
        .unwrap();
        (
            token,
            page.id.to_string(),
            reader.id.to_string(),
            books.id.to_string(),
            document.id.to_string(),
        )
    };
    let vault = Arc::new(Vault {
        _data_dir: dir,
        workspace: Mutex::new(Some(workspace)),
        token,
        page_id,
        reader_id,
        collection_id,
        document_id,
    });
    let shared: Arc<dyn Backend> = vault.clone();
    let server = serve(shared);
    (server, vault)
}

#[test]
fn curl_can_read_the_tree_with_a_token() {
    let (server, vault) = vault_and_server();

    let hit = call(
        server.port,
        "GET",
        "/v1/search?q=colorimeter",
        Some(&vault.token),
        None,
    );
    assert_eq!(hit.status, 200, "{}", hit.body);
    let hits: Value = serde_json::from_str(&hit.body).unwrap();
    assert_eq!(hits.as_array().unwrap().len(), 1, "{hits}");
    assert_eq!(hits[0]["title"], "Chemistry IA");

    let pages = call(server.port, "GET", "/v1/pages", Some(&vault.token), None);
    assert_eq!(pages.status, 200, "{}", pages.body);
    let pages: Value = serde_json::from_str(&pages.body).unwrap();
    assert_eq!(pages[0]["id"], vault.page_id);

    let links = call(
        server.port,
        "GET",
        &format!("/v1/pages/{}/links", vault.page_id),
        Some(&vault.token),
        None,
    );
    assert_eq!(links.status, 200, "{}", links.body);
    let links: Value = serde_json::from_str(&links.body).unwrap();
    assert_eq!(links["id"], vault.page_id);

    let called = call(
        server.port,
        "POST",
        "/v1/tools/list_pages",
        Some(&vault.token),
        Some("{}"),
    );
    assert_eq!(called.status, 200, "{}", called.body);

    // GET /v1/pages/{id} returns the page as Markdown.
    let page = call(
        server.port,
        "GET",
        &format!("/v1/pages/{}", vault.page_id),
        Some(&vault.token),
        None,
    );
    assert_eq!(page.status, 200, "{}", page.body);
    let page: Value = serde_json::from_str(&page.body).unwrap();
    assert_eq!(page["title"], "Chemistry IA");
    let markdown = page["markdown"].as_str().unwrap();
    assert!(markdown.starts_with("# Chemistry IA"), "{markdown}");
    assert!(markdown.contains("colorimeter"), "{markdown}");

    // GET /v1/pages/{id} on a page that links to a private one: the private
    // title never appears, even though it is the link's stored label.
    let reader = call(
        server.port,
        "GET",
        &format!("/v1/pages/{}", vault.reader_id),
        Some(&vault.token),
        None,
    );
    assert_eq!(reader.status, 200, "{}", reader.body);
    let reader: Value = serde_json::from_str(&reader.body).unwrap();
    let reader_markdown = reader["markdown"].as_str().unwrap();
    let reader_text = reader["text"].as_str().unwrap();
    assert!(
        !reader_markdown.contains("Secret diary"),
        "the private title leaked over HTTP Markdown: {reader_markdown}"
    );
    assert!(
        !reader_text.contains("Secret diary"),
        "the private title leaked over HTTP plain text: {reader_text}"
    );

    // Documents over HTTP: metadata, words in the extracted text, and the text
    // itself. Never the original bytes and never a path.
    let documents = call(
        server.port,
        "GET",
        "/v1/documents",
        Some(&vault.token),
        None,
    );
    assert_eq!(documents.status, 200, "{}", documents.body);
    let listed: Value = serde_json::from_str(&documents.body).unwrap();
    assert_eq!(listed[0]["id"], vault.document_id);
    assert!(listed[0].get("path").is_none());
    let found = call(
        server.port,
        "GET",
        "/v1/documents/search?q=colorimeter",
        Some(&vault.token),
        None,
    );
    assert_eq!(found.status, 200, "{}", found.body);
    let found: Value = serde_json::from_str(&found.body).unwrap();
    assert_eq!(found[0]["id"], vault.document_id, "{found}");
    let text = call(
        server.port,
        "GET",
        &format!("/v1/documents/{}/text", vault.document_id),
        Some(&vault.token),
        None,
    );
    assert_eq!(text.status, 200, "{}", text.body);
    let text: Value = serde_json::from_str(&text.body).unwrap();
    assert!(text["text"].as_str().unwrap().contains("Horus PDF marker"));
    assert!(text.get("bytes").is_none());
    assert!(
        reader_markdown.contains("[[Private page]]"),
        "{reader_markdown}"
    );
}

#[test]
fn curl_can_write_a_note_to_the_inbox_but_not_a_private_page() {
    let (server, vault) = vault_and_server();

    // POST /v1/inbox is the friendly route for add_to_inbox.
    let note_body = json!({
        "title": "Saved summary",
        "markdown": "## Facts\n\n- one",
    })
    .to_string();
    let reply = call(
        server.port,
        "POST",
        "/v1/inbox",
        Some(&vault.token),
        Some(&note_body),
    );
    assert_eq!(reply.status, 200, "{}", reply.body);
    let note: Value = serde_json::from_str(&reply.body).unwrap();
    assert_eq!(note["title"], "Saved summary");
    assert_eq!(note["origin_app"], "curl");
    let note_id = note["id"].as_str().unwrap().to_owned();

    // The note is a real page under the Inbox, readable through the read door.
    let page = call(
        server.port,
        "GET",
        &format!("/v1/pages/{note_id}"),
        Some(&vault.token),
        None,
    );
    assert_eq!(page.status, 200, "{}", page.body);
    let page: Value = serde_json::from_str(&page.body).unwrap();
    assert!(
        page["markdown"].as_str().unwrap().contains("Facts"),
        "{page}"
    );

    // suggest_edit on a Private page answers not_found, like a read would.
    let private_id = {
        let mut guard = vault.workspace.lock().unwrap();
        let ws = guard.as_mut().unwrap();
        let page = ws.create_page("Private notes", None, None).unwrap();
        ws.set_page_private(page.id, true).unwrap();
        page.id
    };
    let reply = call(
        server.port,
        "POST",
        "/v1/tools/suggest_edit",
        Some(&vault.token),
        Some(&json!({ "page_id": private_id.to_string(), "markdown": "x" }).to_string()),
    );
    assert_eq!(reply.status, 404, "{}", reply.body);
    let body: Value = serde_json::from_str(&reply.body).unwrap();
    assert_eq!(body["error"]["code"], "not_found");
}

#[test]
fn curl_reads_a_collection_and_its_entries() {
    let (server, vault) = vault_and_server();

    let collections = call(
        server.port,
        "GET",
        "/v1/collections",
        Some(&vault.token),
        None,
    );
    assert_eq!(collections.status, 200, "{}", collections.body);
    let listed: Value = serde_json::from_str(&collections.body).unwrap();
    assert!(listed
        .as_array()
        .unwrap()
        .iter()
        .any(|collection| collection["name"] == "Books" && collection["entry_count"] == 1));

    let entries = call(
        server.port,
        "GET",
        &format!("/v1/collections/{}/entries", vault.collection_id),
        Some(&vault.token),
        None,
    );
    assert_eq!(entries.status, 200, "{}", entries.body);
    let entries: Value = serde_json::from_str(&entries.body).unwrap();
    assert_eq!(entries["collection"]["name"], "Books");
    assert_eq!(entries["entries"][0]["title"], "Dune");
    assert_eq!(
        entries["entries"][0]["values"].as_object().unwrap().len(),
        1
    );

    // A Private collection would be absent; the built-in People list is Private
    // and must not appear even though this app may read collections.
    let text = collections.body.clone();
    assert!(!text.contains("Journal"), "{text}");
    assert!(!text.contains("People"), "{text}");
}

#[test]
fn a_missing_or_wrong_token_is_unauthorized() {
    let (server, _vault) = vault_and_server();
    let no_token = call(server.port, "GET", "/v1/pages", None, None);
    assert_eq!(no_token.status, 401);
    let body: Value = serde_json::from_str(&no_token.body).unwrap();
    assert_eq!(body["error"]["code"], "unauthorized");

    let wrong = call(server.port, "GET", "/v1/pages", Some("horus_wrong"), None);
    assert_eq!(wrong.status, 401);
}

#[test]
fn a_flood_is_rate_limited_with_retry_after() {
    let (server, vault) = vault_and_server();
    let mut last = None;
    for _ in 0..10 {
        last = Some(call(
            server.port,
            "GET",
            "/v1/pages",
            Some(&vault.token),
            None,
        ));
    }
    let reply = last.unwrap();
    assert_eq!(reply.status, 429, "{}", reply.body);
    assert_eq!(reply.retry_after.as_deref(), Some("2"));
    let body: Value = serde_json::from_str(&reply.body).unwrap();
    assert_eq!(body["error"]["code"], "rate_limited");
}

#[test]
fn health_reports_the_lock_without_a_token() {
    let (server, _vault) = vault_and_server();
    let reply = call(server.port, "GET", "/v1/health", None, None);
    assert_eq!(reply.status, 200);
    let body: Value = serde_json::from_str(&reply.body).unwrap();
    assert_eq!(body["ok"], true);
    assert_eq!(body["locked"], false);
}

/// Keeps the port field read, so a future test can reuse the address.
#[allow(dead_code)]
fn port_of(server: &HttpServer) -> u16 {
    let port = AtomicU16::new(server.port);
    port.load(Ordering::SeqCst)
}

/// A door with NO unlocked vault, backed by the plain project store and the
/// mirror of a paired app. Proves Projects answers over HTTP while locked.
struct LockedProjects {
    store: Mutex<ProjectStore>,
    token: String,
    app_id: Uuid,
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

fn locked_projects_and_server() -> (HttpServer, Arc<LockedProjects>, tempfile::TempDir) {
    let data = tempfile::tempdir().unwrap();
    let code = tempfile::tempdir().unwrap();
    let folder = code.path().join("Horus");
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::write(folder.join("README.md"), "# Horus\n\nThe workspace.").unwrap();
    std::fs::write(folder.join("src/main.rs"), "fn main() {}").unwrap();
    let mut store = ProjectStore::open(data.path()).unwrap();
    let project = store.add_project(&folder).unwrap();
    let token = "horus_locked_http_token_0123456789".to_owned();
    let app_id = Uuid::now_v7();
    let scopes = AppScopes {
        sections: std::collections::BTreeSet::from([
            horus_core::door::scopes::PROJECTS_READ.to_owned(),
            horus_core::door::scopes::PROJECTS_WRITE.to_owned(),
        ]),
        ..Default::default()
    };
    let hash = horus_core::door::apps::token_digest(&token);
    store
        .conn()
        .execute(
            "INSERT INTO apps (id, name, token_hash, scopes, cloud_allowed)
             VALUES (?1, ?2, ?3, ?4, 0)",
            rusqlite::params![app_id.to_string(), "curl", &hash[..], scopes.to_json()],
        )
        .unwrap();
    let project_id = project.id;
    let backend = Arc::new(LockedProjects {
        store: Mutex::new(store),
        token: token.clone(),
        app_id,
    });
    let shared: Arc<dyn Backend> = backend.clone();
    let server = serve(shared);
    // Keep the project id reachable through the store for the test.
    let _ = project_id;
    let _ = &token;
    (server, backend, code)
}

#[test]
fn projects_answer_over_http_while_locked_and_the_rest_refuse() {
    let (server, backend, _code) = locked_projects_and_server();

    // GET /v1/projects answers with a token, while locked.
    let projects = call(
        server.port,
        "GET",
        "/v1/projects",
        Some(&backend.token),
        None,
    );
    assert_eq!(projects.status, 200, "{}", projects.body);
    let cards: Value = serde_json::from_str(&projects.body).unwrap();
    assert_eq!(cards[0]["name"], "Horus", "{cards}");

    // GET /v1/projects/{id} and its graph answer too.
    let id = {
        let guard = backend.store.lock().unwrap();
        guard.list_projects().unwrap()[0].id
    };
    let one = call(
        server.port,
        "GET",
        &format!("/v1/projects/{id}"),
        Some(&backend.token),
        None,
    );
    assert_eq!(one.status, 200, "{}", one.body);
    let graph = call(
        server.port,
        "GET",
        &format!("/v1/projects/{id}/graph?depth=2"),
        Some(&backend.token),
        None,
    );
    assert_eq!(graph.status, 200, "{}", graph.body);
    let graph: Value = serde_json::from_str(&graph.body).unwrap();
    assert!(graph["nodes"].as_array().unwrap().len() > 1, "{graph}");

    // A note can be written while locked.
    let note = call(
        server.port,
        "POST",
        &format!("/v1/projects/{id}/notes"),
        Some(&backend.token),
        Some(&json!({"markdown": "# Auth lives in session.rs"}).to_string()),
    );
    assert_eq!(note.status, 200, "{}", note.body);
    let note: Value = serde_json::from_str(&note.body).unwrap();
    assert_eq!(note["title"], "Auth lives in session.rs");

    // Every Life route keeps refusing with the readable locked sentence.
    for path in ["/v1/pages", "/v1/search?q=x"] {
        let reply = call(server.port, "GET", path, Some(&backend.token), None);
        assert_eq!(reply.status, 423, "{path}: {}", reply.body);
        let body: Value = serde_json::from_str(&reply.body).unwrap();
        assert_eq!(body["error"]["code"], "locked", "{path}: {body}");
        assert!(
            body["error"]["message"]
                .as_str()
                .unwrap()
                .contains("Horus is locked"),
            "{body}"
        );
    }

    // Revoking while locked takes effect on the next request.
    backend.with(|store| {
        store
            .conn()
            .execute(
                "UPDATE apps SET revoked_at = 1 WHERE id = ?1",
                [backend.app_id.to_string()],
            )
            .unwrap();
    });
    let after = call(
        server.port,
        "GET",
        "/v1/projects",
        Some(&backend.token),
        None,
    );
    assert_eq!(after.status, 401, "{}", after.body);
}
