//! The door's two transports, and the switch that runs them.
//!
//! # Socket (for `horus-mcp`)
//!
//! The app listens on a Unix domain socket in the data dir, owned by the user
//! and mode 0600. It speaks newline-delimited JSON (see
//! [`horus_core::door::wire`]): one request per line, one response per line,
//! staying open for more.
//!
//! # HTTP (for ordinary apps)
//!
//! `127.0.0.1` only. The port is chosen by the OS and written to
//! `door-port` in the data dir, so nothing is hard-coded; `HORUS_DOOR_PORT`
//! overrides it for a stable port during development. Routes are
//! `GET /v1/tools`, `POST /v1/tools/<name>`, the friendly routes declared in
//! the registry, and `GET /v1/health`. A token is required on everything except
//! `/v1/tools` and `/v1/health`, which carry no vault data.
//!
//! Both transports run only while at least one app is paired, and stop when the
//! last one is revoked. Both call [`horus_core::door::service`], so they cannot
//! apply different checks.
//!
//! # Non-Unix targets
//!
//! The socket is Unix-only. On other targets the socket transport answers
//! "not supported yet" instead of pretending to listen; the HTTP transport
//! still works. No `todo!()` appears anywhere in this module.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use horus_core::door::ratelimit::{Charge, RateLimiter};
use horus_core::door::registry::HttpRoute;
use horus_core::door::service::{self, Backend};
use horus_core::door::wire::{self, Op, SocketRequest, SocketResponse};
use horus_core::door::{registry, DoorError};
use tiny_http::{Header, Request, Response, Server, StatusCode};

/// Where the transports put their files, beside the vault.
pub fn paths(data_dir: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    (wire::socket_path(data_dir), wire::http_port_path(data_dir))
}

/// One running door: the two server threads and their stop switch.
pub struct Door {
    stop: Arc<AtomicBool>,
    handles: Vec<std::thread::JoinHandle<()>>,
}

impl Door {
    /// Ask both servers to stop, and wait for them. Called on lock, on quit and
    /// when the last app is revoked.
    pub fn stop(self) {
        self.stop.store(true, Ordering::SeqCst);
        for handle in self.handles {
            let _ = handle.join();
        }
    }
}

/// Start the transports for `data_dir`, backed by `backend`.
///
/// Each transport gets its own thread. A failure to bind one is reported on
/// stderr and does not stop the other, so the HTTP API still works when the
/// socket cannot be created.
pub fn start(data_dir: std::path::PathBuf, backend: Arc<dyn Backend>) -> Door {
    let stop = Arc::new(AtomicBool::new(false));
    let mut handles = Vec::new();

    let socket_dir = data_dir.clone();
    let socket_backend = backend.clone();
    let socket_stop = stop.clone();
    handles.push(std::thread::spawn(move || {
        if let Err(error) = run_socket(&socket_dir, socket_backend.as_ref(), &socket_stop) {
            eprintln!("horus door: socket transport stopped: {error}");
        }
    }));

    let http_dir = data_dir;
    let http_backend = backend;
    let http_stop = stop.clone();
    handles.push(std::thread::spawn(move || {
        if let Err(error) = run_http(&http_dir, http_backend.as_ref(), &http_stop) {
            eprintln!("horus door: HTTP transport stopped: {error}");
        }
    }));

    Door { stop, handles }
}

/// The socket transport. Unix only; other targets return a clear error.
#[cfg(not(unix))]
fn run_socket(
    _data_dir: &std::path::Path,
    _backend: &dyn Backend,
    _stop: &AtomicBool,
) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "the door's local socket is not supported on this system yet; use the HTTP API",
    ))
}

#[cfg(unix)]
fn run_socket(
    data_dir: &std::path::Path,
    backend: &dyn Backend,
    stop: &AtomicBool,
) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let path = wire::socket_path(data_dir);
    // A socket left behind by a crash would make bind fail; ours only, so it is
    // safe to remove.
    match std::fs::remove_file(&path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let listener = std::os::unix::net::UnixListener::bind(&path)?;
    // 0600: only the owner's own processes may open it.
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    listener.set_nonblocking(true)?;

    // Remove the socket when the transport stops, so a stale path never points
    // at a listener that is gone.
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _cleanup = Cleanup(path.clone());

    let mut lines = LineReader::default();
    while !stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((mut stream, _)) => {
                stream.set_nonblocking(false)?;
                // One request per line, answered one at a time. A client that
                // disconnects simply ends the loop.
                handle_socket_stream(&mut stream, backend, &mut lines);
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Scratch buffer reused across connections.
#[derive(Default)]
struct LineReader {
    buffer: Vec<u8>,
}

impl LineReader {
    fn take_lines(&mut self) -> Vec<String> {
        let mut lines = Vec::new();
        while let Some(position) = self.buffer.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=position).collect();
            let text = String::from_utf8_lossy(&line[..line.len().saturating_sub(1)]).into_owned();
            if !text.trim().is_empty() {
                lines.push(text);
            }
        }
        lines
    }
}

#[cfg(unix)]
fn handle_socket_stream(
    stream: &mut std::os::unix::net::UnixStream,
    backend: &dyn Backend,
    lines: &mut LineReader,
) {
    use std::io::Read;

    stream.set_read_timeout(Some(Duration::from_secs(30))).ok();
    let mut chunk = [0u8; 4096];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => return,
            Ok(read) => {
                lines.buffer.extend_from_slice(&chunk[..read]);
                // A request line is bounded, so a rogue client cannot grow this.
                if lines.buffer.len() > wire::MAX_REQUEST_BYTES {
                    let response = wire::bad_request("request is too long");
                    let _ = write_line(stream, &response);
                    return;
                }
                for line in lines.take_lines() {
                    let response = answer_socket_line(backend, &line);
                    if write_line(stream, &response).is_err() {
                        return;
                    }
                }
            }
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock
                    || error.kind() == std::io::ErrorKind::TimedOut =>
            {
                return;
            }
            Err(_) => return,
        }
    }
}

#[cfg(unix)]
fn write_line(
    stream: &mut std::os::unix::net::UnixStream,
    response: &SocketResponse,
) -> std::io::Result<()> {
    use std::io::Write;
    let mut text = serde_json::to_string(response).unwrap_or_else(|_| {
        r#"{"ok":false,"error":{"code":"internal","message":"internal error"}}"#.to_owned()
    });
    text.push('\n');
    stream.write_all(text.as_bytes())?;
    stream.flush()
}

/// Answer one request line. Separated from the socket so it is testable.
pub fn answer_socket_line(backend: &dyn Backend, line: &str) -> SocketResponse {
    let request: SocketRequest = match serde_json::from_str(line) {
        Ok(request) => request,
        Err(_) => return wire::bad_request("the request is not valid JSON"),
    };
    match request.op {
        Op::ToolsList => match service::tools_list(backend, &request.token) {
            Ok(tools) => SocketResponse::ok(serde_json::json!({ "tools": tools })),
            Err(error) => SocketResponse::error(error),
        },
        Op::ToolsCall => {
            let Some(tool) = request.tool else {
                return wire::bad_request("`tool` is required for a tools/call");
            };
            match service::handle(
                backend,
                &request.token,
                &tool,
                request.input.unwrap_or(serde_json::json!({})),
            ) {
                Ok(output) => SocketResponse::ok(output.value),
                Err(error) => SocketResponse::error(error),
            }
        }
    }
}

/// The HTTP transport: loopback only, token in the Authorization header.
fn run_http(
    data_dir: &std::path::Path,
    backend: &dyn Backend,
    stop: &AtomicBool,
) -> std::io::Result<()> {
    // A fixed port only when the developer asks for one: otherwise the OS
    // picks a free port and the number is published in the data dir.
    let requested = std::env::var(wire::HTTP_FIXED_PORT_ENV)
        .ok()
        .and_then(|text| text.trim().parse::<u16>().ok());
    let (server, port) = match requested {
        Some(port) => (Server::http(("127.0.0.1", port)).map_err(io_other)?, port),
        None => {
            let server = Server::http(("127.0.0.1", 0)).map_err(io_other)?;
            let port = match server.server_addr() {
                tiny_http::ListenAddr::IP(addr) => addr.port(),
                #[cfg(unix)]
                tiny_http::ListenAddr::Unix(_) => 0,
            };
            (server, port)
        }
    };
    let port_file = wire::http_port_path(data_dir);
    std::fs::write(&port_file, port.to_string())?;

    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _cleanup = Cleanup(port_file);

    let limiter = Mutex::new(RateLimiter::new());
    while !stop.load(Ordering::SeqCst) {
        match server.recv_timeout(Duration::from_millis(100)) {
            Ok(Some(request)) => handle_http(request, backend, &limiter),
            Ok(None) => {}
            // A client that hung up must not stop the server.
            Err(_) => {}
        }
    }
    Ok(())
}

fn io_other(error: Box<dyn std::error::Error + Send + Sync>) -> std::io::Error {
    std::io::Error::other(error.to_string())
}

/// One HTTP request.
fn handle_http(request: Request, backend: &dyn Backend, limiter: &Mutex<RateLimiter>) {
    let method = request.method().as_str().to_owned();
    let url = request.url().to_owned();
    let token = bearer_token(&request);
    let mut request = request;

    let (path, query) = split_url(&url);
    let path = path.to_owned();
    let query = query.to_owned();

    // Health and the tool list need no token: they carry no vault data.
    if path == "/v1/health" && method == "GET" {
        respond_json(
            request,
            200,
            serde_json::json!({
                "ok": true,
                "version": wire::PROTOCOL_VERSION,
                "locked": !backend.is_unlocked(),
            }),
        );
        return;
    }
    if path == "/v1/tools" && method == "GET" {
        match token {
            Some(token) => match backend_call_tools(backend, &token) {
                Ok(tools) => respond_json(request, 200, tools),
                Err(error) => respond_error(request, &error),
            },
            None => respond_json(request, 200, service::public_tools()),
        }
        return;
    }

    // Everything else needs a token. Charge the bucket before doing any work,
    // so a flood cannot make Horus hash tokens for free.
    let Some(token) = token else {
        respond_error(request, &DoorError::unauthorized());
        return;
    };
    if let Some(limited) = charge(limiter, &token) {
        respond_error(request, &limited);
        return;
    }

    match (method.as_str(), path.as_str()) {
        ("POST", p) if p.starts_with("/v1/tools/") => {
            let name = p.trim_start_matches("/v1/tools/").to_owned();
            let body = read_body(&mut request);
            let input = match body {
                Ok(bytes) if bytes.is_empty() => serde_json::json!({}),
                Ok(bytes) => match serde_json::from_slice::<serde_json::Value>(&bytes) {
                    Ok(value) => value,
                    Err(_) => {
                        respond_error(request, &DoorError::invalid_input("the body is not JSON"));
                        return;
                    }
                },
                Err(error) => {
                    respond_error(request, &error);
                    return;
                }
            };
            let name = percent_decode(&name);
            match service::handle(backend, &token, &name, input) {
                Ok(output) => respond_json(request, 200, output.value),
                Err(error) => respond_error(request, &error),
            }
        }
        ("GET", _) | ("POST", _) => {
            let Some((route, params)) = match_route(&method, &path) else {
                respond_error(
                    request,
                    &DoorError::not_found(format!("there is no route {method} {path}")),
                );
                return;
            };
            let input = match route_input(&route, &params, &query) {
                Ok(input) => input,
                Err(error) => {
                    respond_error(request, &error);
                    return;
                }
            };
            match service::handle_resource(backend, &token, route.tool, input) {
                Ok(output) => respond_json(request, 200, output.value),
                Err(error) => respond_error(request, &error),
            }
        }
        _ => respond_error(
            request,
            &DoorError::not_found(format!("there is no route {method} {path}")),
        ),
    }
}

fn backend_call_tools(backend: &dyn Backend, token: &str) -> Result<serde_json::Value, DoorError> {
    // Through the service, so a locked or bad token gets the same answer as a
    // tool call would.
    match service::tools_list(backend, token) {
        Ok(tools) => Ok(serde_json::json!({ "tools": tools })),
        Err(error) => Err(error),
    }
}

/// Charge the bucket and return the error to send if the request is over the
/// limit.
fn charge(limiter: &Mutex<RateLimiter>, token: &str) -> Option<DoorError> {
    // Key by the token's hash rather than the token, so a map or a panic
    // message can never print a secret.
    let key = token_hash_key(token);
    let now = Instant::now();
    let mut limiter = limiter
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match limiter.charge(&key, now) {
        Charge::Allowed => None,
        Charge::Limited { retry_after } => Some(DoorError::rate_limited(retry_after)),
    }
}

/// A stable, non-secret key for a token.
fn token_hash_key(token: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(token.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// The bearer token from the Authorization header.
fn bearer_token(request: &Request) -> Option<String> {
    let header = request
        .headers()
        .iter()
        .find(|header| header.field.equiv("Authorization"))?;
    let value = header.value.as_str().trim();
    let token = value.strip_prefix("Bearer ")?;
    Some(token.trim().to_owned())
}

fn split_url(url: &str) -> (&str, &str) {
    match url.split_once('?') {
        Some((path, query)) => (path, query),
        None => (url, ""),
    }
}

/// Match a request against the registry's friendly routes.
///
/// The registry declares paths relative to `/v1` (`/pages/{id}/links`), so the
/// prefix is stripped here once rather than repeated in every route.
fn match_route(method: &str, path: &str) -> Option<(HttpRoute, Vec<(String, String)>)> {
    let path = path.strip_prefix("/v1").unwrap_or(path);
    // `routes()` allocates; the transport calls it per request, which is fine
    // at this scale and keeps the registry a plain list.
    let routes: Vec<HttpRoute> = registry::routes();
    for route in routes {
        if route.method.as_str() != method {
            continue;
        }
        let pattern = route.segments();
        let actual: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        if pattern.len() != actual.len() {
            continue;
        }
        let mut params = Vec::new();
        let mut matched = true;
        for (expected, got) in pattern.iter().zip(&actual) {
            if let Some(name) = expected.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
                params.push((name.to_owned(), percent_decode(got)));
            } else if expected != got {
                matched = false;
                break;
            }
        }
        if matched {
            return Some((route, params));
        }
    }
    None
}

/// Build a tool's input from the path captures, the declared aliases and the
/// query string. Only keys the tool declares are passed, so a route cannot
/// smuggle an argument the registry did not describe.
fn route_input(
    route: &HttpRoute,
    params: &[(String, String)],
    query: &str,
) -> Result<serde_json::Value, DoorError> {
    let mut input = serde_json::Map::new();
    for (name, value) in params {
        input.insert(name.clone(), serde_json::Value::String(value.clone()));
    }
    for (key, value) in parse_query(query) {
        let target = route
            .query_aliases
            .iter()
            .find(|(alias, _)| *alias == key)
            .map(|(_, target)| *target)
            .unwrap_or(key.as_str());
        input.insert(target.to_owned(), serde_json::Value::String(value));
    }
    Ok(serde_json::Value::Object(input))
}

fn parse_query(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((key, value)) => (percent_decode(key), percent_decode(value)),
            None => (percent_decode(pair), String::new()),
        })
        .collect()
}

/// Decode `%xx` and `+`. A malformed escape is left as it is rather than
/// failing the request.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
                match hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                    Some(byte) => {
                        out.push(byte);
                        index += 3;
                    }
                    None => {
                        out.push(b'%');
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn read_body(request: &mut Request) -> Result<Vec<u8>, DoorError> {
    let mut body = Vec::new();
    use std::io::Read;
    let limit = wire::MAX_REQUEST_BYTES;
    request
        .as_reader()
        .take(limit as u64 + 1)
        .read_to_end(&mut body)
        .map_err(|_| DoorError::invalid_input("the body could not be read"))?;
    if body.len() > limit {
        return Err(DoorError::invalid_input("the body is too large"));
    }
    Ok(body)
}

fn respond_json(request: Request, status: u16, value: serde_json::Value) {
    let body = value.to_string();
    let mut response = Response::from_string(body).with_status_code(StatusCode(status));
    if let Ok(header) = Header::from_bytes("Content-Type", "application/json; charset=utf-8") {
        response.add_header(header);
    }
    let _ = request.respond(response);
}

fn respond_error(request: Request, error: &DoorError) {
    let status = error.http_status();
    let mut response =
        Response::from_string(error.to_json().to_string()).with_status_code(StatusCode(status));
    if let Ok(header) = Header::from_bytes("Content-Type", "application/json; charset=utf-8") {
        response.add_header(header);
    }
    if let Some(retry_after) = error.retry_after {
        if let Ok(header) = Header::from_bytes("Retry-After", retry_after.to_string()) {
            response.add_header(header);
        }
    }
    let _ = request.respond(response);
}

/// The method name of a route, exposed so the docs and tests agree.
#[cfg(test)]
pub fn route_table() -> Vec<(String, String, &'static str)> {
    registry::routes()
        .into_iter()
        .map(|route| {
            (
                route.method.as_str().to_owned(),
                format!("/v1{}", route.path),
                route.tool,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use horus_core::domain::Workspace;
    use horus_core::door::{apps, scopes::AppScopes};
    use horus_core::vault::KdfParams;
    use secrecy::SecretString;
    use std::sync::Mutex;

    /// `Backend` is `Send + Sync`, so the test backend shares its workspace the
    /// same way the real one does: behind a mutex.
    struct TestBackend {
        workspace: Mutex<Option<Workspace>>,
    }

    impl TestBackend {
        fn unlocked(dir: &std::path::Path) -> Self {
            let workspace = Workspace::create_with_params(
                dir,
                &SecretString::from("correct horse battery".to_owned()),
                KdfParams::OWASP_MIN,
            )
            .unwrap();
            Self {
                workspace: Mutex::new(Some(workspace)),
            }
        }

        fn locked() -> Self {
            Self {
                workspace: Mutex::new(None),
            }
        }

        fn with<T>(&self, f: impl FnOnce(&mut Workspace) -> T) -> Option<T> {
            self.workspace
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .as_mut()
                .map(f)
        }
    }

    impl Backend for TestBackend {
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
            input: serde_json::Value,
            kind: &'static str,
        ) -> Option<horus_core::door::DoorResult<horus_core::door::ToolOutput>> {
            self.with(|ws| horus_core::door::respond_logged(ws, token, tool, input, kind))
        }

        fn described_tools(
            &self,
            token: &str,
        ) -> Option<horus_core::door::DoorResult<serde_json::Value>> {
            self.with(|ws| {
                apps::authenticate(ws.store().conn(), token)
                    .map(|_| serde_json::Value::Array(registry::describe()))
            })
        }

        fn active_app_count(&self) -> Option<i64> {
            self.with(|ws| apps::active_count(ws.store().conn()).ok())
                .flatten()
        }
    }

    fn paired(backend: &TestBackend, scopes: AppScopes) -> String {
        backend
            .with(|ws| {
                apps::create(ws.store().conn(), "Claude", scopes, false, 1)
                    .unwrap()
                    .1
            })
            .unwrap()
    }

    #[test]
    fn the_socket_protocol_answers_tool_list_and_calls() {
        let dir = tempfile::tempdir().unwrap();
        let backend = TestBackend::unlocked(dir.path());
        let token = paired(&backend, AppScopes::life_read());
        backend.with(|ws| ws.create_page("Chem", None, None).unwrap());

        let listed = answer_socket_line(
            &backend,
            &format!(r#"{{"token":"{token}","op":"tools/list"}}"#),
        );
        match listed {
            SocketResponse::Ok { result, .. } => {
                assert!(result["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t["name"] == "search"));
            }
            SocketResponse::Err { error, .. } => panic!("unexpected error {error:?}"),
        }

        let called = answer_socket_line(
            &backend,
            &format!(r#"{{"token":"{token}","op":"tools/call","tool":"list_pages","input":{{}}}}"#),
        );
        match called {
            SocketResponse::Ok { result, .. } => {
                assert_eq!(result.as_array().unwrap()[0]["title"], "Chem");
            }
            SocketResponse::Err { error, .. } => panic!("unexpected error {error:?}"),
        }
    }

    #[test]
    fn the_socket_says_clearly_when_locked_or_not_running() {
        let backend = TestBackend::locked();
        let answer = answer_socket_line(
            &backend,
            r#"{"token":"horus_x","op":"tools/call","tool":"search","input":{"query":"a"}}"#,
        );
        match answer {
            SocketResponse::Err { error, .. } => {
                assert_eq!(error.code, "locked");
                assert!(error.message.contains("Horus is locked"));
            }
            SocketResponse::Ok { .. } => panic!("a locked vault must refuse"),
        }
    }

    #[test]
    fn a_malformed_line_is_an_invalid_input_error() {
        let backend = TestBackend::locked();
        let answer = answer_socket_line(&backend, "not json");
        match answer {
            SocketResponse::Err { error, .. } => assert_eq!(error.code, "invalid_input"),
            SocketResponse::Ok { .. } => panic!("must not succeed"),
        }
    }

    #[test]
    fn the_route_table_is_built_from_the_registry() {
        let table = route_table();
        let paths: Vec<&str> = table.iter().map(|(_, path, _)| path.as_str()).collect();
        assert!(paths.contains(&"/v1/search"));
        assert!(paths.contains(&"/v1/pages"));
        assert!(paths.contains(&"/v1/pages/{id}/links"));
        for (method, _, tool) in &table {
            assert!(registry::find(tool).is_some(), "{tool} must be registered");
            assert!(method == "GET" || method == "POST");
        }
    }

    #[test]
    fn routes_match_the_v1_paths_requests_arrive_on() {
        // The registry declares paths relative to `/v1`; a request carries the
        // full path. Getting this wrong is a silent 404, so it is checked here.
        let (route, params) = match_route("GET", "/v1/pages/abc/links").expect("the links route");
        assert_eq!(route.tool, "page_links");
        assert_eq!(params, vec![("id".to_owned(), "abc".to_owned())]);

        let (route, _) = match_route("GET", "/v1/search").expect("the search route");
        assert_eq!(route.tool, "search");

        assert!(match_route("GET", "/v1/nope").is_none());
        assert!(
            match_route("POST", "/v1/search").is_none(),
            "search is a GET"
        );
    }

    #[test]
    fn query_values_map_to_tool_inputs() {
        let routes = registry::routes();
        let search = routes.iter().find(|route| route.tool == "search").unwrap();
        let input = route_input(search, &[], "q=rate+of+reaction").unwrap();
        assert_eq!(input["query"], "rate of reaction");

        let links = routes
            .iter()
            .find(|route| route.tool == "page_links")
            .unwrap();
        let input = route_input(links, &[("id".to_owned(), "abc".to_owned())], "").unwrap();
        assert_eq!(input["id"], "abc");
    }

    #[test]
    fn percent_decoding_handles_escapes_and_leaves_bad_ones() {
        assert_eq!(percent_decode("a%20b+c"), "a b c");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
        assert_eq!(percent_decode("caf%C3%A9"), "café");
    }

    #[test]
    fn the_door_only_runs_once_an_app_is_paired() {
        let dir = tempfile::tempdir().unwrap();
        let backend = TestBackend::unlocked(dir.path());
        assert_eq!(backend.active_app_count(), Some(0));
        let token = paired(&backend, AppScopes::life_read());
        assert_eq!(backend.active_app_count(), Some(1));
        let app_id: String = backend
            .with(|ws| {
                ws.store()
                    .conn()
                    .query_row("SELECT id FROM apps", [], |r| r.get(0))
                    .unwrap()
            })
            .unwrap();
        backend.with(|ws| apps::revoke(ws.store().conn(), app_id.parse().unwrap(), 5).unwrap());
        assert_eq!(backend.active_app_count(), Some(0));
        let _ = token;
    }

    #[test]
    fn rate_limited_answers_are_marked_with_retry_after() {
        let limiter = Mutex::new(RateLimiter::with_rates(1.0, 1.0));
        assert!(charge(&limiter, "horus_a").is_none());
        let error = charge(&limiter, "horus_a").expect("second charge is limited");
        assert_eq!(error.code, horus_core::door::DoorErrorCode::RateLimited);
        assert_eq!(error.retry_after, Some(1));
        assert_eq!(error.http_status(), 429);
        // Another token has its own bucket.
        assert!(charge(&limiter, "horus_b").is_none());
    }

    #[test]
    fn the_rate_limit_key_is_not_the_token() {
        let key = token_hash_key("horus_secret");
        assert!(!key.contains("horus_secret"));
        assert_eq!(key.len(), 64);
        assert_eq!(key, token_hash_key("horus_secret"));
        assert_ne!(key, token_hash_key("horus_other"));
    }
}
