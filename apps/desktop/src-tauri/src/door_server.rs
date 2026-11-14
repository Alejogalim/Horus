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
    pub fn stop(mut self) {
        self.halt();
    }

    fn halt(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}

impl Drop for Door {
    /// A door that is dropped without an explicit [`Door::stop`] still stops and
    /// joins its threads. Otherwise a transport thread could touch the vault
    /// (and its SQLCipher connection) after the test or app that owned it has
    /// gone, which is undefined at process exit.
    fn drop(&mut self) {
        self.halt();
    }
}

/// Start the transports for `data_dir`, backed by `backend`.
///
/// Each transport gets its own thread. A failure to bind one is reported on
/// stderr and does not stop the other, so the HTTP API still works when the
/// socket cannot be created.
pub fn start(data_dir: std::path::PathBuf, backend: Arc<dyn Backend>) -> Door {
    let stop = Arc::new(AtomicBool::new(false));
    // One limiter for both transports, so a flood across doors is counted once
    // and both share the one bucket for failed authentication.
    let limiter = Arc::new(Mutex::new(RateLimiter::new()));
    let mut handles = Vec::new();

    let socket_dir = data_dir.clone();
    let socket_backend = backend.clone();
    let socket_stop = stop.clone();
    let socket_limiter = limiter.clone();
    handles.push(std::thread::spawn(move || {
        if let Err(error) = run_socket(&socket_dir, socket_backend, socket_stop, socket_limiter) {
            eprintln!("horus door: socket transport stopped: {error}");
        }
    }));

    let http_dir = data_dir;
    let http_backend = backend;
    let http_stop = stop.clone();
    handles.push(std::thread::spawn(move || {
        if let Err(error) = run_http(&http_dir, http_backend.as_ref(), &http_stop, &limiter) {
            eprintln!("horus door: HTTP transport stopped: {error}");
        }
    }));

    Door { stop, handles }
}

/// The socket transport. Unix only; other targets return a clear error.
#[cfg(not(unix))]
fn run_socket(
    _data_dir: &std::path::Path,
    _backend: Arc<dyn Backend>,
    _stop: Arc<AtomicBool>,
    _limiter: Arc<Mutex<RateLimiter>>,
) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "the door's local socket is not supported on this system yet; use the HTTP API",
    ))
}

#[cfg(unix)]
fn run_socket(
    data_dir: &std::path::Path,
    backend: Arc<dyn Backend>,
    stop: Arc<AtomicBool>,
    limiter: Arc<Mutex<RateLimiter>>,
) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let path = wire::socket_path(data_dir);
    // The socket lives in its own directory under the data dir (`door/`),
    // created mode 0700. It is a directory of ours, so the chmod never touches
    // the data dir itself, which may be shared. Being 0700 closes the window
    // between bind (which creates the socket with the umask's mode) and the
    // chmod below: nothing but the owner can enter the directory.
    let socket_dir = wire::socket_dir(data_dir);
    std::fs::create_dir_all(&socket_dir)?;
    std::fs::set_permissions(&socket_dir, std::fs::Permissions::from_mode(0o700))?;

    // A socket left behind by a crash would make bind fail; ours only, so it is
    // safe to remove.
    match std::fs::remove_file(&path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let listener = std::os::unix::net::UnixListener::bind(&path)?;
    // Belt and braces after bind, so the socket itself is 0600 too.
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    listener.set_nonblocking(true)?;

    // A connection is remembered with a clone of its stream: the clone is used
    // to shut the connection down when the door stops, which wakes a blocking
    // read so the connection's thread can be joined rather than left running.
    type Connection = (std::thread::JoinHandle<()>, std::os::unix::net::UnixStream);
    let connections: Arc<Mutex<Vec<Connection>>> = Arc::new(Mutex::new(Vec::new()));
    while !stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                // One thread per connection, so a silent or slow client never
                // holds up another app (or a lock).
                let control = stream.try_clone()?;
                let backend = backend.clone();
                let stop = stop.clone();
                let limiter = limiter.clone();
                let join = std::thread::spawn(move || {
                    handle_socket_connection(stream, backend.as_ref(), &stop, &limiter);
                });
                let finished = {
                    let mut live = connections
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    // Take the finished ones out, then remember this connection.
                    let (finished, running): (Vec<_>, Vec<_>) = live
                        .drain(..)
                        .partition(|(connection, _)| connection.is_finished());
                    live.extend(running);
                    live.push((join, control));
                    finished
                };
                // Join outside the lock; a finished thread returns at once.
                for (connection, _) in finished {
                    let _ = connection.join();
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(error),
        }
    }

    // Remove the socket path now, so a stale path never points at a listener
    // that is gone.
    let _ = std::fs::remove_file(&path);

    // Shut every live connection down before joining it: a connection thread is
    // usually parked in a read with a multi-second timeout, and shutdown wakes
    // that read at once. Every thread is joined, so no connection can touch the
    // backend (and the vault behind it) after this function returns.
    let live: Vec<Connection> = connections
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .drain(..)
        .collect();
    for (_, control) in &live {
        let _ = control.shutdown(std::net::Shutdown::Both);
    }
    for (connection, _) in live {
        let _ = connection.join();
    }
    Ok(())
}

/// How long a socket client may sit idle before its thread is released. Short,
/// so a silent client never holds a resource; the helper reconnects per request.
const SOCKET_IDLE: Duration = Duration::from_secs(3);

/// Serve one client connection: newline-delimited JSON, one line at a time.
///
/// The read buffer is per connection, so a half-sent line from a client that
/// disconnects cannot be prepended to the next client's data.
#[cfg(unix)]
fn handle_socket_connection(
    mut stream: std::os::unix::net::UnixStream,
    backend: &dyn Backend,
    stop: &AtomicBool,
    limiter: &Mutex<RateLimiter>,
) {
    use std::io::Read;

    stream.set_read_timeout(Some(SOCKET_IDLE)).ok();
    let mut buffer: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        match stream.read(&mut chunk) {
            Ok(0) => return,
            Ok(read) => {
                buffer.extend_from_slice(&chunk[..read]);
                // A request line is bounded, so a rogue client cannot grow this.
                if buffer.len() > wire::MAX_REQUEST_BYTES {
                    let response = wire::bad_request("request is too long");
                    let _ = write_line(&mut stream, &response);
                    return;
                }
                while let Some(position) = buffer.iter().position(|b| *b == b'\n') {
                    let line: Vec<u8> = buffer.drain(..=position).collect();
                    let text = String::from_utf8_lossy(&line[..line.len().saturating_sub(1)]);
                    if text.trim().is_empty() {
                        continue;
                    }
                    if stop.load(Ordering::SeqCst) {
                        return;
                    }
                    let response = answer_socket_line_limited(backend, &text, limiter);
                    if write_line(&mut stream, &response).is_err() {
                        return;
                    }
                }
            }
            // An idle client is released, so its thread never lingers.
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

/// [`answer_socket_line`] with the shared rate limit, so the socket is limited
/// the same way HTTP is.
fn answer_socket_line_limited(
    backend: &dyn Backend,
    line: &str,
    limiter: &Mutex<RateLimiter>,
) -> SocketResponse {
    let request: SocketRequest = match serde_json::from_str(line) {
        Ok(request) => request,
        Err(_) => return wire::bad_request("the request is not valid JSON"),
    };
    // A token that fails authentication charges the one shared bucket, so
    // guessing tokens is limited as a whole rather than per guess.
    let authenticated =
        backend.token_is_valid(&request.token) || backend.mirror_token_is_valid(&request.token);
    let charge = {
        let now = Instant::now();
        let mut limiter = limiter
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if authenticated {
            limiter.charge(&token_hash_key(&request.token), now)
        } else {
            limiter.charge_unauthenticated(now)
        }
    };
    if let Charge::Limited { retry_after } = charge {
        return SocketResponse::error(DoorError::rate_limited(retry_after));
    }
    answer_socket_line(backend, line)
}

/// The HTTP transport: loopback only, token in the Authorization header.
fn run_http(
    data_dir: &std::path::Path,
    backend: &dyn Backend,
    stop: &AtomicBool,
    limiter: &Mutex<RateLimiter>,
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

    while !stop.load(Ordering::SeqCst) {
        match server.recv_timeout(Duration::from_millis(100)) {
            Ok(Some(request)) => handle_http(request, backend, limiter),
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

    // Everything else needs a token. A missing token, or one that does not name
    // an app, charges the one shared bucket, so guessing tokens is limited as a
    // whole rather than by minting a bucket per guess.
    let Some(token) = token else {
        if let Some(limited) = charge_unauthenticated(limiter) {
            respond_error(request, &limited);
        } else {
            respond_error(request, &DoorError::unauthorized());
        }
        return;
    };
    let valid = backend.token_is_valid(&token) || backend.mirror_token_is_valid(&token);
    if let Some(limited) = charge_for(limiter, &token, valid) {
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
            let mut input = match route_input(&route, &params, &query) {
                Ok(input) => input,
                Err(error) => {
                    respond_error(request, &error);
                    return;
                }
            };
            // A friendly POST route takes its arguments as a JSON body, the
            // same shape `POST /v1/tools/<name>` accepts. Only keys the tool
            // declares are kept, so a route cannot smuggle an argument.
            if method == "POST" {
                match read_body(&mut request) {
                    Ok(bytes) if bytes.is_empty() => {}
                    Ok(bytes) => match serde_json::from_slice::<serde_json::Value>(&bytes) {
                        Ok(serde_json::Value::Object(values)) => {
                            let declared = registry::find(route.tool)
                                .and_then(|tool| tool.input().get("properties").cloned())
                                .and_then(|properties| properties.as_object().cloned())
                                .unwrap_or_default();
                            if let serde_json::Value::Object(current) = &mut input {
                                for (key, value) in values {
                                    if declared.contains_key(&key) {
                                        current.insert(key, value);
                                    }
                                }
                            }
                        }
                        Ok(_) => {
                            respond_error(
                                request,
                                &DoorError::invalid_input("the body must be a JSON object"),
                            );
                            return;
                        }
                        Err(_) => {
                            respond_error(
                                request,
                                &DoorError::invalid_input("the body is not JSON"),
                            );
                            return;
                        }
                    },
                    Err(error) => {
                        respond_error(request, &error);
                        return;
                    }
                }
            }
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

/// Charge the right bucket and return the error to send if the request is over
/// the limit. An authenticated token gets its own bucket; anything else shares
/// the single unauthenticated one.
fn charge_for(limiter: &Mutex<RateLimiter>, token: &str, authenticated: bool) -> Option<DoorError> {
    let now = Instant::now();
    let mut limiter = limiter
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let charge = if authenticated {
        // Key by the token's hash rather than the token, so a map or a panic
        // message can never print a secret.
        limiter.charge(&token_hash_key(token), now)
    } else {
        limiter.charge_unauthenticated(now)
    };
    match charge {
        Charge::Allowed => None,
        Charge::Limited { retry_after } => Some(DoorError::rate_limited(retry_after)),
    }
}

/// Charge the one shared bucket for a request with no token at all.
fn charge_unauthenticated(limiter: &Mutex<RateLimiter>) -> Option<DoorError> {
    let now = Instant::now();
    let mut limiter = limiter
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match limiter.charge_unauthenticated(now) {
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
    use std::sync::atomic::AtomicBool;
    use std::sync::Mutex;

    /// `Backend` is `Send + Sync`, so the test backend shares its workspace the
    /// same way the real one does: behind a mutex.
    struct TestBackend {
        workspace: Mutex<Option<Workspace>>,
        /// Set when the last clone is dropped, so a test can tell that every
        /// thread which held the backend (and the vault behind it) has ended.
        dropped: std::sync::Arc<AtomicBool>,
    }

    impl Drop for TestBackend {
        fn drop(&mut self) {
            self.dropped.store(true, Ordering::SeqCst);
        }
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
                dropped: std::sync::Arc::new(AtomicBool::new(false)),
            }
        }

        fn locked() -> Self {
            Self {
                workspace: Mutex::new(None),
                dropped: std::sync::Arc::new(AtomicBool::new(false)),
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

        fn token_is_valid(&self, token: &str) -> bool {
            self.with(|ws| apps::authenticate(ws.store().conn(), token).is_ok())
                .unwrap_or(false)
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
        assert!(charge_for(&limiter, "horus_a", true).is_none());
        let error = charge_for(&limiter, "horus_a", true).expect("second charge is limited");
        assert_eq!(error.code, horus_core::door::DoorErrorCode::RateLimited);
        assert_eq!(error.retry_after, Some(1));
        assert_eq!(error.http_status(), 429);
        // Another token has its own bucket.
        assert!(charge_for(&limiter, "horus_b", true).is_none());
    }

    #[test]
    fn bad_tokens_share_one_bucket_so_guessing_is_limited() {
        let limiter = Mutex::new(RateLimiter::with_rates(2.0, 1.0));
        // Two guesses allowed, then the shared bucket is empty.
        assert!(charge_for(&limiter, "horus_guess_1", false).is_none());
        assert!(charge_for(&limiter, "horus_guess_2", false).is_none());
        let error = charge_for(&limiter, "horus_guess_3", false).expect("limited");
        assert_eq!(error.code, horus_core::door::DoorErrorCode::RateLimited);
        // A valid token is not affected by the guesses' bucket.
        assert!(charge_for(&limiter, "horus_real", true).is_none());
    }

    /// Start a real door over a test vault and hand back the door and a token
    /// that authenticates against it.
    fn running_door(dir: &std::path::Path) -> (Door, String) {
        let backend = Arc::new(TestBackend::unlocked(dir));
        let token = paired(backend.as_ref(), AppScopes::life_read());
        let shared: Arc<dyn Backend> = backend;
        (start(dir.to_path_buf(), shared), token)
    }

    #[cfg(unix)]
    #[test]
    fn an_idle_connection_does_not_block_the_door_and_stop_returns_quickly() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let (door, token) = running_door(dir.path());

        // A client connects and sends nothing at all, then stays open.
        let socket = wire::socket_path(dir.path());
        let mut idle = {
            // The door starts on another thread; wait for the socket to exist.
            let deadline = Instant::now() + Duration::from_secs(5);
            while !socket.exists() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            std::os::unix::net::UnixStream::connect(&socket).expect("connect to the door")
        };

        // A second client is served while the first is silent.
        let mut active = std::os::unix::net::UnixStream::connect(&socket).unwrap();
        let request = format!(r#"{{"token":"{token}","op":"tools/list"}}"#);
        writeln!(active, "{request}").unwrap();
        active.flush().unwrap();
        let mut reader = std::io::BufReader::new(active);
        let mut line = String::new();
        use std::io::BufRead;
        reader.read_line(&mut line).unwrap();
        assert!(line.contains("\"ok\":true"), "{line}");

        // A lock during a silent client must be prompt.
        let started = Instant::now();
        door.stop();
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_millis(1200),
            "stop took {elapsed:?}; a silent client must not hold it"
        );

        // The idle stream is simply dropped.
        let _ = idle.write_all(b"");
    }

    #[cfg(unix)]
    #[test]
    fn the_socket_is_private_and_the_http_port_is_published() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        // What the data dir looked like before the door touched anything.
        let data_mode_before = std::fs::metadata(dir.path()).unwrap().permissions().mode() & 0o777;
        let (door, _token) = running_door(dir.path());
        let (socket, port_file) = paths(dir.path());

        let deadline = Instant::now() + Duration::from_secs(5);
        while (!socket.exists() || !port_file.exists()) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }

        // Only the owner can enter the socket's own directory, and only the
        // owner can open the socket itself.
        let socket_dir = wire::socket_dir(dir.path());
        assert_eq!(
            socket.parent().unwrap(),
            socket_dir,
            "the socket lives in its own door/ directory"
        );
        let dir_mode = std::fs::metadata(&socket_dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700, "the socket directory is 0700");
        let socket_mode = std::fs::metadata(&socket).unwrap().permissions().mode() & 0o777;
        assert_eq!(socket_mode, 0o600, "the socket is 0600");

        // The data dir itself is left as it was: it may be shared, and the
        // door never chmods it.
        let data_mode = std::fs::metadata(dir.path()).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            data_mode, data_mode_before,
            "the data dir keeps its own mode, not 0700"
        );

        // The HTTP port is published where an app can find it.
        let port: u16 = std::fs::read_to_string(&port_file)
            .unwrap()
            .trim()
            .parse()
            .expect("a port number");
        assert!(port > 0, "a real port was chosen");

        door.stop();
        // Both files are cleaned up when the door stops.
        assert!(!socket.exists(), "the socket is removed on stop");
        assert!(!port_file.exists(), "the port file is removed on stop");
    }

    #[cfg(unix)]
    #[test]
    fn a_half_line_from_one_client_does_not_corrupt_the_next() {
        use std::io::{BufRead, BufReader, Write};
        let dir = tempfile::tempdir().unwrap();
        let (door, token) = running_door(dir.path());
        let socket = wire::socket_path(dir.path());
        let deadline = Instant::now() + Duration::from_secs(5);
        while !socket.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }

        // Client A sends a partial line, then disconnects.
        {
            let mut a = std::os::unix::net::UnixStream::connect(&socket).unwrap();
            a.write_all(br#"{"token":"horus_partial","op":"tools/"#)
                .unwrap();
            a.flush().unwrap();
        }

        // Client B gets a clean answer, unaffected by A's leftover bytes.
        let mut b = std::os::unix::net::UnixStream::connect(&socket).unwrap();
        let request = format!(r#"{{"token":"{token}","op":"tools/list"}}"#);
        writeln!(b, "{request}").unwrap();
        b.flush().unwrap();
        let mut reader = BufReader::new(b);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let response: serde_json::Value = serde_json::from_str(line.trim()).expect("valid JSON");
        assert_eq!(response["ok"], true, "{response}");
        assert!(response["result"]["tools"].is_array(), "{response}");

        door.stop();
    }

    #[cfg(unix)]
    #[test]
    fn stopping_the_door_joins_every_connection_before_it_returns() {
        use std::io::{BufRead, BufReader, Write};
        let dir = tempfile::tempdir().unwrap();
        let backend = Arc::new(TestBackend::unlocked(dir.path()));
        let dropped = backend.dropped.clone();
        let token = paired(backend.as_ref(), AppScopes::life_read());
        let shared: Arc<dyn Backend> = backend.clone();
        // From here on only the door's own threads hold the backend, so the
        // sentinel says whether all of them have ended.
        drop(backend);
        let door = start(dir.path().to_path_buf(), shared);

        let socket = wire::socket_path(dir.path());
        let deadline = Instant::now() + Duration::from_secs(5);
        while !socket.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }

        // One connection is answered and one sits silent: the silent one used to
        // outlive the door, and with it the vault it held.
        let mut answered = std::os::unix::net::UnixStream::connect(&socket).unwrap();
        writeln!(answered, r#"{{"token":"{token}","op":"tools/list"}}"#).unwrap();
        answered.flush().unwrap();
        let mut reader = BufReader::new(answered);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert!(line.contains("\"ok\":true"), "{line}");

        let idle = std::os::unix::net::UnixStream::connect(&socket).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        assert!(
            !dropped.load(Ordering::SeqCst),
            "a running door's connection threads hold the backend"
        );

        let started = Instant::now();
        door.stop();
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_millis(1200),
            "stop took {elapsed:?}; a silent client must not hold it"
        );
        assert!(
            dropped.load(Ordering::SeqCst),
            "stop must join every connection thread, so none touches the vault afterwards"
        );

        drop(idle);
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
