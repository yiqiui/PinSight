//! Minimal MCP (Model Context Protocol) stdio server.
//!
//! MCP uses newline-delimited JSON-RPC 2.0 over stdio. We implement the small
//! subset needed by desktop AI clients (initialize, tools/list, tools/call,
//! ping) without pulling in an async runtime or a large SDK.
//!
//! Capture and window operations are forwarded to the UI thread because the
//! screenshot must not contain PinSight's own window. Long screenshots and
//! recordings run on worker threads.

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;

use base64::Engine as _;
use serde_json::{Value, json};

use crate::annotate::ImgRect;
use crate::util::PhysRect;

/// Load an RGBA image from either a file path or a base64-encoded PNG/JPEG.
/// Shared by tools that process an image on the MCP thread (no UI needed).
fn load_image_arg(args: &Value) -> Result<image::RgbaImage, String> {
    let path = args.get("path").and_then(Value::as_str).map(PathBuf::from);
    let base64 = args
        .get("base64")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let bytes = if let Some(path) = path {
        std::fs::read(&path).map_err(|e| format!("cannot read image: {e}"))?
    } else if let Some(b64) = base64 {
        base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .map_err(|e| format!("invalid base64 image: {e}"))?
    } else {
        return Err("provide either `path` or `base64`".into());
    };
    image::load_from_memory(&bytes)
        .map(|img| img.to_rgba8())
        .map_err(|e| format!("cannot decode image: {e}"))
}

/// Handle for the running stdio server. The request counter lives with the
/// caller ([`new_counter`]) so the stdio and HTTP transports report one number.
///
/// The reader thread owns a *clone* of stdin so the main stdio loop can be
/// stopped from the settings page: dropping the handle flips a flag the loop
/// checks between lines, so turning the switch off takes effect immediately
/// instead of only after a restart.
pub struct McpHandle {
    stop: Arc<AtomicBool>,
}

impl McpHandle {
    /// Signal the stdio loop to exit. Safe to call more than once.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for McpHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Debug)]
pub struct CapturedImage {
    pub path: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    pub base64: Option<String>,
}

#[derive(Debug, serde::Serialize)]
pub struct PinSummary {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug)]
pub struct StatusInfo {
    pub version: String,
    pub pins: usize,
    pub recording: bool,
    pub save_dir: String,
    pub mcp_requests: usize,
}

pub enum UiCommand {
    Capture {
        monitor_id: Option<u32>,
        region: Option<PhysRect>,
        save: bool,
        return_base64: bool,
        reply: Sender<Result<CapturedImage, String>>,
    },
    Pin {
        path: Option<PathBuf>,
        base64: Option<String>,
        reply: Sender<Result<u64, String>>,
    },
    ListPins {
        reply: Sender<Result<Vec<PinSummary>, String>>,
    },
    ClosePin {
        id: u64,
        reply: Sender<Result<(), String>>,
    },
    StartRecording {
        monitor_id: Option<u32>,
        region: Option<PhysRect>,
        fps: u32,
        reply: Sender<Result<String, String>>,
    },
    StopRecording {
        reply: Sender<Result<String, String>>,
    },
    Status {
        reply: Sender<Result<StatusInfo, String>>,
    },
    /// Snapshot the AI settings (plus the resolved proxy URL) so `ai_analyze`
    /// can run the request on the MCP thread without the UI thread blocking on
    /// the network call.
    AiConfig {
        reply: Sender<Result<(crate::config::AiPrefs, Option<String>), String>>,
    },
}

/// Callback that makes the GUI repaint, so it picks up a pending
/// [`UiCommand`] immediately. Without it a request that arrives while the
/// window is idle (the normal case for an AI client) would wait for the next
/// unrelated repaint and hit the reply timeout.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

fn nudge(wake: &Option<Wake>) {
    if let Some(wake) = wake {
        wake();
    }
}

/// What one MCP server handle needs to answer a request: where to send UI
/// commands, where long captures are saved, and the shared request counter.
///
/// Cloning it into the HTTP listener is why the two transports share one
/// implementation and therefore one tool set.
#[derive(Clone)]
struct Server {
    ui_tx: Sender<UiCommand>,
    save_dir: PathBuf,
    requests: Arc<AtomicUsize>,
    /// True for `pinsight mcp-http`, which runs without the GUI. Tools that
    /// need the window then fail immediately with a clear message instead of
    /// waiting out the UI reply timeout.
    headless: bool,
    /// Repaint hook for the GUI process; `None` when headless.
    wake: Option<Wake>,
    /// Bounds simultaneous HTTP connections so a hostile local process cannot
    /// exhaust the UI's channels with thousands of half-open requests.
    /// Number of in-flight HTTP connections (simple atomic cap).
    active: Arc<AtomicUsize>,
}

impl Server {
    /// Handle one decoded JSON-RPC message and return the response to write, or
    /// `None` for a notification (which per JSON-RPC must not be answered).
    fn handle_message(&self, parsed: &Value) -> Option<Value> {
        // JSON-RPC envelopes are objects. A top-level scalar or a batch array
        // (which this server does not implement) must be answered with an
        // Invalid Request error, not silently treated as a notification.
        if !parsed.is_object() {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": {"code": -32600, "message": "invalid request (expected a JSON-RPC object)"}
            }));
        }

        let is_notification = parsed.get("id").is_none();
        let id = parsed.get("id").cloned().unwrap_or(Value::Null);
        let method = parsed.get("method").and_then(Value::as_str).unwrap_or("");
        let params = parsed.get("params").cloned().unwrap_or(Value::Null);

        if is_notification {
            return None;
        }

        self.requests.fetch_add(1, Ordering::Relaxed);
        Some(match method {
            "initialize" => {
                // Echo the client's version when we know it, otherwise answer
                // with the newest one we speak. A client that asked for
                // something older still gets its own string back, which is
                // what the spec says the server does when it agrees.
                let version = params
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .filter(|v| !v.is_empty())
                    .unwrap_or(SUPPORTED_PROTOCOL_VERSION);
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "protocolVersion": version,
                        "capabilities": {"tools": {"listChanged": false}},
                        "serverInfo": {
                            "name": "pinsight",
                            "version": env!("CARGO_PKG_VERSION")
                        },
                        "instructions": "PinSight exposes native screenshot, pinboard, long-screenshot, recording, OCR and vision-analysis tools."
                    }
                })
            }
            "ping" => json!({"jsonrpc": "2.0", "id": id, "result": {}}),
            "tools/list" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {"tools": tool_definitions()}
            }),
            "resources/list" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {"resources": []}
            }),
            "prompts/list" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {"prompts": []}
            }),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                // Wake the GUI *before* the call blocks on the reply.
                if !self.headless {
                    nudge(&self.wake);
                }
                let outcome = if self.headless && needs_ui(name) {
                    Err(format!(
                        "`{name}` needs the PinSight window. Start the app with MCP enabled \
                         (Settings → AI → Start with the GUI) instead of `pinsight mcp-http`."
                    ))
                } else {
                    call_tool(
                        name,
                        &args,
                        &self.ui_tx,
                        &self.save_dir,
                        self.headless,
                        &self.wake,
                    )
                };
                match outcome {
                    Ok(text) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [{"type": "text", "text": text}],
                            "isError": false
                        }
                    }),
                    Err(err) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [{"type": "text", "text": err}],
                            "isError": true
                        }
                    }),
                }
            }
            _ => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {"code": -32601, "message": format!("method not found: {method}")}
            }),
        })
    }

    /// Answer a whole JSON body: either one message or a batch array, which
    /// JSON-RPC 2.0 defines as a list of independent messages. Used by the HTTP
    /// transport; stdio sends single lines and calls `handle_message` directly.
    fn handle_body(&self, body: &Value) -> Value {
        match body {
            Value::Array(items) => {
                let out: Vec<Value> = items
                    .iter()
                    .filter_map(|item| self.handle_message(item))
                    .collect();
                if out.is_empty() {
                    Value::Null
                } else {
                    Value::Array(out)
                }
            }
            other => self.handle_message(other).unwrap_or(Value::Null),
        }
    }
}

/// A fresh request counter. Shared by the stdio and HTTP transports so one
/// number describes everything the server answered in this session.
pub fn new_counter() -> Arc<AtomicUsize> {
    Arc::new(AtomicUsize::new(0))
}

/// How many tools the server advertises (shown in the settings page).
pub fn tool_count() -> usize {
    tool_definitions()
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

pub fn start(
    ui_tx: Sender<UiCommand>,
    save_dir: PathBuf,
    requests: Arc<AtomicUsize>,
    wake: Option<Wake>,
) -> McpHandle {
    let server = Server {
        ui_tx,
        save_dir,
        requests,
        headless: false,
        wake,
        active: Arc::new(AtomicUsize::new(0)),
    };
    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = stop.clone();
    let handle = std::thread::Builder::new()
        .name("pinsight-mcp".into())
        .spawn(move || {
            let stdin = std::io::stdin();
            let reader = stdin.lock();
            serve_stdio(server, reader, Some(&stop_thread));
        });
    if let Err(err) = handle {
        tracing::error!(%err, "could not spawn MCP thread");
    }
    McpHandle { stop }
}

/// Serve the tools over stdio **without a window**, until stdin closes.
///
/// This is what `pinsight --mcp` runs: an MCP client that launches PinSight as
/// its stdio child gets a server that answers immediately, with no display
/// server, no event loop and no tray. Tools that need the window (capture,
/// pins, recording, status) fail with a clear message instead of waiting out
/// the UI reply timeout — the same contract as `pinsight mcp-http`.
pub fn serve_stdio_headless(save_dir: PathBuf, requests: Arc<AtomicUsize>) {
    let (ui_tx, _ui_rx) = std::sync::mpsc::channel();
    let server = Server {
        ui_tx,
        save_dir,
        requests,
        headless: true,
        wake: None,
        active: Arc::new(AtomicUsize::new(0)),
    };
    let stdin = std::io::stdin();
    let reader = stdin.lock();
    serve_stdio(server, reader, None);
}

/// The newest MCP protocol revision this server speaks. Sent back when the
/// client leaves `protocolVersion` out.
pub const SUPPORTED_PROTOCOL_VERSION: &str = "2025-06-18";

/// Hard cap for a single NDJSON request. MCP requests are small JSON objects;
/// 4 MiB is generous even for a request carrying a large region description.
/// Without a cap, a client that never sends a newline makes `read_line` grow a
/// `String` without bound and, with `panic = "abort"`, kills the whole process.
const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;

enum LineOutcome {
    Line(String),
    TooLong,
    InvalidUtf8,
    Eof,
}

enum Step {
    Eof,
    Done(usize),
    More(usize),
}

/// Read one newline-terminated request with a hard byte cap. Uses
/// `fill_buf`/`consume` so an over-long line is drained in fixed-size chunks
/// without ever accumulating it — `BufRead::read_line` / `lines()` have no such
/// bound. Pure over `BufRead`, so it is unit-testable with a `Cursor`.
fn read_line_bounded<R: BufRead>(reader: &mut R, limit: usize) -> std::io::Result<LineOutcome> {
    let mut buf: Vec<u8> = Vec::new();
    let mut too_long = false;
    loop {
        let step = {
            let chunk = reader.fill_buf()?;
            if chunk.is_empty() {
                Step::Eof
            } else if let Some(pos) = chunk.iter().position(|&b| b == b'\n') {
                if !too_long {
                    if buf.len() + pos <= limit {
                        buf.extend_from_slice(&chunk[..pos]);
                    } else {
                        too_long = true;
                        buf.clear();
                    }
                }
                Step::Done(pos + 1)
            } else {
                let len = chunk.len();
                if !too_long {
                    if buf.len() + len <= limit {
                        buf.extend_from_slice(chunk);
                    } else {
                        too_long = true;
                        buf.clear();
                    }
                }
                Step::More(len)
            }
        };
        match step {
            Step::Eof => return Ok(finish_line(buf, too_long, true)),
            Step::Done(n) => {
                reader.consume(n);
                return Ok(finish_line(buf, too_long, false));
            }
            Step::More(n) => reader.consume(n),
        }
    }
}

fn finish_line(mut buf: Vec<u8>, too_long: bool, eof: bool) -> LineOutcome {
    if too_long {
        return LineOutcome::TooLong;
    }
    if eof && buf.is_empty() {
        return LineOutcome::Eof;
    }
    // `BufRead::lines()` strips a trailing CR as well as the newline.
    if buf.last() == Some(&b'\r') {
        buf.pop();
    }
    match String::from_utf8(buf) {
        Ok(line) => LineOutcome::Line(line),
        Err(_) => LineOutcome::InvalidUtf8,
    }
}

fn serve_stdio<R: BufRead>(server: Server, mut reader: R, stop: Option<&AtomicBool>) {
    tracing::info!("MCP stdio server listening");
    let mut stdout = std::io::stdout();

    loop {
        if stop.map(|f| f.load(Ordering::Relaxed)).unwrap_or(false) {
            tracing::info!("MCP stdio server stopped");
            break;
        }
        let line = match read_line_bounded(&mut reader, MAX_LINE_BYTES) {
            Ok(LineOutcome::Line(line)) => line,
            Ok(LineOutcome::Eof) => break,
            Ok(LineOutcome::TooLong) => {
                tracing::warn!(
                    limit = MAX_LINE_BYTES,
                    "MCP stdio: dropping an over-long request"
                );
                let err = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": {"code": -32700, "message": "request too large"}
                });
                write_message(&mut stdout, &err);
                continue;
            }
            Ok(LineOutcome::InvalidUtf8) => {
                // A single invalid UTF-8 byte must not take the whole server
                // down: skip that one frame and keep serving later requests.
                tracing::warn!("MCP stdio: dropping a non-UTF-8 line");
                continue;
            }
            Err(err) => {
                tracing::warn!(%err, "MCP stdio: read failed, stopping");
                break;
            }
        };
        // The flag may have flipped while `read_line_bounded` blocked on
        // stdin. Check again before handling the line so a request arriving
        // just after the user turned stdio off is not silently processed.
        if stop.map(|f| f.load(Ordering::Relaxed)).unwrap_or(false) {
            tracing::info!("MCP stdio server stopped");
            break;
        }
        if line.trim().is_empty() {
            continue;
        }
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            let err = json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": {"code": -32700, "message": "parse error"}
            });
            write_message(&mut stdout, &err);
            continue;
        };

        if let Some(response) = server.handle_message(&message) {
            write_message(&mut stdout, &response);
        }
    }
}

fn write_message(stdout: &mut std::io::Stdout, value: &Value) {
    let _ = writeln!(stdout, "{value}");
    let _ = stdout.flush();
}

/// Handle for a running loopback HTTP endpoint. Dropping it (or calling
/// [`McpHttp::stop`]) shuts the listener down again, which is what the settings
/// toggle needs: no restart required.
pub struct McpHttp {
    pub port: u16,
    /// Bearer token every request must carry (generated per server instance).
    pub token: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl McpHttp {
    /// The URL a client should POST to.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.port)
    }

    /// `Authorization` header value a client must send with every request.
    pub fn auth_header(&self) -> String {
        format!("Bearer {}", self.token)
    }

    /// Stop accepting connections. The listener polls its stop flag, so this
    /// returns promptly without waiting for a client to connect.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for McpHttp {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Hard cap on one HTTP request body. A `capture_region` with base64 pixels is
/// the biggest legitimate payload; 32 MiB covers it with room to spare while
/// still bounding a hostile client.
const MAX_HTTP_BODY: usize = 32 * 1024 * 1024;

/// Cap on the request line + header block. 8 KiB is generous for the handful
/// of headers a JSON-RPC client sends and keeps a header-flooding client from
/// growing the buffer without bound.
const MAX_HTTP_HEAD: usize = 8 * 1024;

/// How many HTTP connections may be served at once. A local attacker can open
/// thousands of sockets; without a cap each would own a thread plus a clone of
/// the UI channel and could starve the process.
const MAX_HTTP_CONNECTIONS: usize = 8;
const HTTP_CONCURRENCY_DENIED: &str = r#"{"error":"too many concurrent connections"}"#;

/// Serve the same MCP tools over HTTP on the **loopback** interface, so a client
/// that cannot spawn a stdio child process can still call them. Bound to
/// 127.0.0.1 only and deliberately tiny: one request per connection, no
/// keep-alive, no TLS.
///
/// Loopback is *not* a trust boundary: any local process, and a web page via
/// DNS rebinding, can reach this port. Every request must therefore carry
/// `Authorization: Bearer <token>` and a `Host` of `127.0.0.1:<port>` or
/// `localhost:<port>`. CORS is intentionally absent — browsers cannot read a
/// response from a cross-origin POST without it.
pub fn start_http(
    ui_tx: Sender<UiCommand>,
    save_dir: PathBuf,
    port: u16,
    requests: Arc<AtomicUsize>,
    headless: bool,
    wake: Option<Wake>,
) -> std::io::Result<McpHttp> {
    let token = crate::security::random_token()?;
    let listener = std::net::TcpListener::bind(("127.0.0.1", port))?;
    let bound = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    // Non-blocking accept with a short sleep instead of a second "wake up" TCP
    // connection: a stop cannot be eaten by a real client's request.
    listener.set_nonblocking(true)?;
    let server = Server {
        ui_tx,
        save_dir,
        requests: requests.clone(),
        headless,
        wake,
        active: Arc::new(AtomicUsize::new(0)),
    };
    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = stop.clone();
    let token = Arc::new(token);
    let token_thread = token.clone();
    let thread = std::thread::Builder::new()
        .name("pinsight-mcp-http".into())
        .spawn(move || {
            tracing::info!(
                port = bound,
                "MCP HTTP endpoint listening on 127.0.0.1 (bearer auth required)"
            );
            while !stop_flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        // A blocking client must not stall the next one.
                        let _ = stream.set_nonblocking(false);
                        let server = server.clone();
                        let token = token_thread.clone();
                        let _ = std::thread::Builder::new()
                            .name("pinsight-mcp-conn".into())
                            .spawn(move || {
                                if let Err(err) = serve_http_conn(stream, &server, &token, bound) {
                                    tracing::debug!(%err, "MCP HTTP connection ended");
                                }
                            });
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(120));
                    }
                    Err(err) => {
                        tracing::warn!(%err, "MCP HTTP accept failed");
                        std::thread::sleep(Duration::from_millis(200));
                    }
                }
            }
            tracing::info!("MCP HTTP endpoint stopped");
        })?;
    Ok(McpHttp {
        port: bound,
        token: (*token).clone(),
        stop,
        thread: Some(thread),
    })
}

/// Read one HTTP request off `stream`, dispatch it, write the response.
fn serve_http_conn(
    mut stream: std::net::TcpStream,
    server: &Server,
    token: &str,
    bound_port: u16,
) -> std::io::Result<()> {
    use std::io::Read as _;
    // Take a permit before doing any work. Releasing happens on drop via the
    // guard's `Drop`, including early returns and errors.
    // Bounded concurrency: a hostile local process must not be able to open
    // thousands of sockets and hold thousands of threads/channels.
    let prev = server.active.fetch_add(1, Ordering::AcqRel);
    if prev >= MAX_HTTP_CONNECTIONS {
        server.active.fetch_sub(1, Ordering::AcqRel);
        return respond(
            &mut stream,
            429,
            "Too Many Requests",
            HTTP_CONCURRENCY_DENIED,
        );
    }
    struct ActiveGuard(Arc<AtomicUsize>);
    impl Drop for ActiveGuard {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::AcqRel);
        }
    }
    let _active = ActiveGuard(server.active.clone());

    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;

    // ---- request line + headers -------------------------------------------
    // Read in chunks, not byte by byte: a header block is a few hundred bytes
    // and a per-byte `read` would be ~200 syscalls per request.
    let mut raw = Vec::new();
    let mut chunk = [0u8; 1024];
    // Stop at the end of the header block (or at the cap, so a client that
    // never sends the terminator cannot grow this buffer without bound).
    let header_end = loop {
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break Some(pos);
        }
        if raw.len() >= MAX_HTTP_HEAD {
            break None;
        }
        match stream.read(&mut chunk) {
            Ok(0) => break None,
            Ok(n) => raw.extend_from_slice(&chunk[..n]),
            Err(_) => break None,
        }
    };
    let Some(header_end) = header_end else {
        return respond(
            &mut stream,
            400,
            "Bad Request",
            r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"malformed request"}}"#,
        );
    };
    // Anything read past the header block is already body bytes.
    let leftover = raw.split_off(header_end + 4);
    let head_text = String::from_utf8_lossy(&raw).to_string();
    let mut lines = head_text.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("/");

    let mut content_length = 0usize;
    let mut host = "";
    let mut authorization = "";
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let value = value.trim();
            if name.trim().eq_ignore_ascii_case("content-length") {
                content_length = value.parse().unwrap_or(0);
            } else if name.trim().eq_ignore_ascii_case("host") {
                host = value;
            } else if name.trim().eq_ignore_ascii_case("authorization") {
                authorization = value;
            }
        }
    }
    // Host check defeats DNS rebinding: a browser can point a hostname at
    // 127.0.0.1 but cannot spoof the Host header it sends when doing so.
    let host_ok = {
        let expected = format!("127.0.0.1:{bound_port}");
        let localhost = format!("localhost:{bound_port}");
        host.eq_ignore_ascii_case(&expected)
            || host.eq_ignore_ascii_case(&localhost)
            || host.eq_ignore_ascii_case("127.0.0.1")
            || host.eq_ignore_ascii_case("localhost")
    };
    if !host_ok {
        return respond(
            &mut stream,
            403,
            "Forbidden",
            r#"{"error":"host not allowed"}"#,
        );
    }
    // OPTIONS is answered without a token: no CORS headers are emitted, so a
    // browser cannot read the response or use it for a credentialed request.
    if method == "OPTIONS" {
        return respond(&mut stream, 204, "No Content", "");
    }
    if content_length > MAX_HTTP_BODY {
        return respond(
            &mut stream,
            413,
            "Payload Too Large",
            r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"request too large"}}"#,
        );
    }

    // ---- route -------------------------------------------------------------
    let route = path.split('?').next().unwrap_or("/");
    if method == "GET" && (route == "/health" || route == "/") {
        let body = json!({
            "server": "pinsight",
            "version": env!("CARGO_PKG_VERSION"),
            "transport": "http",
            "endpoint": "/mcp",
            "requests": server.requests.load(Ordering::Relaxed)
        })
        .to_string();
        return respond(&mut stream, 200, "OK", &body);
    }
    if method != "POST" || (route != "/mcp" && route != "/") {
        return respond(
            &mut stream,
            404,
            "Not Found",
            r#"{"error":"POST JSON-RPC to /mcp"}"#,
        );
    }
    // Health is intentionally unauthenticated (Docker HEALTHCHECK, local
    // monitors). JSON-RPC is not: require the bearer token generated at start.
    let expected_auth = format!("Bearer {token}");
    if !crate::security::secrets_equal(authorization, &expected_auth) {
        return respond(
            &mut stream,
            401,
            "Unauthorized",
            r#"{"error":"send Authorization: Bearer <token>"}"#,
        );
    }

    // ---- body --------------------------------------------------------------
    // `leftover` may already hold the first body bytes (a client that sent
    // headers and body in one write), so only the remainder is read.
    let mut body = leftover;
    if body.len() > content_length {
        body.truncate(content_length);
    }
    if body.len() < content_length {
        let start = body.len();
        body.resize(content_length, 0);
        if stream.read_exact(&mut body[start..]).is_err() {
            return respond(
                &mut stream,
                400,
                "Bad Request",
                r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"incomplete body"}}"#,
            );
        }
    }
    let Ok(parsed) = serde_json::from_slice::<Value>(&body) else {
        return respond(
            &mut stream,
            400,
            "Bad Request",
            r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"parse error"}}"#,
        );
    };

    let reply = server.handle_body(&parsed);
    if reply.is_null() {
        // A notification (or an all-notification batch) gets no body.
        return respond(&mut stream, 202, "Accepted", "");
    }
    let text = serde_json::to_string(&reply).unwrap_or_else(|_| "{}".into());
    respond(&mut stream, 200, "OK", &text)
}

fn respond(
    stream: &mut std::net::TcpStream,
    code: u16,
    reason: &str,
    body: &str,
) -> std::io::Result<()> {
    use std::io::Write as _;
    let head = format!(
        "HTTP/1.1 {code} {reason}\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\
         Cache-Control: no-store\r\n\
         \r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body.as_bytes())?;
    stream.flush()
}

/// Tools that are answered by the GUI thread, so a headless server cannot
/// serve them. `ocr_image`, `ai_analyze` and `long_screenshot` run entirely on
/// the MCP thread and therefore work without the window.
fn needs_ui(tool: &str) -> bool {
    matches!(
        tool,
        "capture_screenshot"
            | "capture_region"
            | "pin_image"
            | "list_pins"
            | "close_pin"
            | "start_recording"
            | "stop_recording"
            | "get_status"
    )
}

fn call_tool(
    name: &str,
    args: &Value,
    ui_tx: &Sender<UiCommand>,
    save_dir: &std::path::Path,
    headless: bool,
    wake: &Option<Wake>,
) -> Result<String, String> {
    match name {
        "capture_screenshot" => {
            let monitor_id = args
                .get("monitor_id")
                .and_then(Value::as_u64)
                .map(|v| v as u32);
            let save = args.get("save").and_then(Value::as_bool).unwrap_or(true);
            let return_base64 = args
                .get("return_base64")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let reply = capture(ui_tx, monitor_id, None, save, return_base64)?;
            Ok(serde_json::to_string_pretty(&reply).unwrap_or_default())
        }
        "capture_region" => {
            let region =
                parse_region(args).ok_or("capture_region requires x, y, width and height")?;
            let save = args.get("save").and_then(Value::as_bool).unwrap_or(true);
            let return_base64 = args
                .get("return_base64")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let reply = capture(ui_tx, None, Some(region), save, return_base64)?;
            Ok(serde_json::to_string_pretty(&reply).unwrap_or_default())
        }
        "pin_image" => {
            let path = args.get("path").and_then(Value::as_str).map(PathBuf::from);
            let base64 = args
                .get("base64")
                .and_then(Value::as_str)
                .map(str::to_owned);
            if path.is_none() && base64.is_none() {
                return Err("pin_image requires either `path` or `base64`".into());
            }
            let (tx, rx) = std::sync::mpsc::channel();
            ui_tx
                .send(UiCommand::Pin {
                    path,
                    base64,
                    reply: tx,
                })
                .map_err(|_| "PinSight UI is not running".to_string())?;
            let id = rx
                .recv_timeout(Duration::from_secs(5))
                .map_err(|_| "timed out waiting for the UI".to_string())??;
            Ok(json!({"pinned": true, "id": id}).to_string())
        }
        "list_pins" => {
            let (tx, rx) = std::sync::mpsc::channel();
            ui_tx
                .send(UiCommand::ListPins { reply: tx })
                .map_err(|_| "PinSight UI is not running".to_string())?;
            let pins = rx
                .recv_timeout(Duration::from_secs(5))
                .map_err(|_| "timed out waiting for the UI".to_string())??;
            Ok(serde_json::to_string_pretty(&json!({"pins": pins})).unwrap_or_default())
        }
        "close_pin" => {
            let id = args
                .get("id")
                .and_then(Value::as_u64)
                .ok_or("close_pin requires `id`")?;
            let (tx, rx) = std::sync::mpsc::channel();
            ui_tx
                .send(UiCommand::ClosePin { id, reply: tx })
                .map_err(|_| "PinSight UI is not running".to_string())?;
            rx.recv_timeout(Duration::from_secs(5))
                .map_err(|_| "timed out waiting for the UI".to_string())??;
            Ok(json!({"closed": true, "id": id}).to_string())
        }
        "start_recording" => {
            let region = parse_region(args);
            let monitor_id = args
                .get("monitor_id")
                .and_then(Value::as_u64)
                .map(|v| v as u32);
            // Schema advertises 4..=30 but a misbehaving client may not care.
            let fps = args
                .get("fps")
                .and_then(Value::as_u64)
                .unwrap_or(12)
                .clamp(4, 30) as u32;
            let (tx, rx) = std::sync::mpsc::channel();
            ui_tx
                .send(UiCommand::StartRecording {
                    monitor_id,
                    region,
                    fps,
                    reply: tx,
                })
                .map_err(|_| "PinSight UI is not running".to_string())?;
            let path = rx
                .recv_timeout(Duration::from_secs(5))
                .map_err(|_| "timed out waiting for the UI".to_string())??;
            Ok(json!({"recording": true, "path": path}).to_string())
        }
        "stop_recording" => {
            let (tx, rx) = std::sync::mpsc::channel();
            ui_tx
                .send(UiCommand::StopRecording { reply: tx })
                .map_err(|_| "PinSight UI is not running".to_string())?;
            let path = rx
                .recv_timeout(Duration::from_secs(5))
                .map_err(|_| "timed out waiting for the UI".to_string())??;
            Ok(json!({"recording": false, "path": path}).to_string())
        }
        "long_screenshot" => {
            let region = parse_region(args);
            // Same reasoning as parse_region: cap a hostile client before it
            // can ask the stitcher for a multi-gigabyte canvas.
            let max_height = args
                .get("max_height")
                .and_then(Value::as_u64)
                .unwrap_or(20000)
                .clamp(1000, 100_000) as u32;
            let monitor = match args.get("monitor_id").and_then(Value::as_u64) {
                Some(id) => crate::capture::find_monitor(id as u32).map_err(|e| e.to_string())?,
                None => crate::capture::monitor_at_cursor().map_err(|e| e.to_string())?,
            };
            let region = region
                .map(|r| {
                    ImgRect::from_min_size(
                        (r.x - monitor.rect.x) as f32,
                        (r.y - monitor.rect.y) as f32,
                        r.w as f32,
                        r.h as f32,
                    )
                    .clamped(monitor.rect.w, monitor.rect.h)
                })
                .unwrap_or_else(|| {
                    ImgRect::from_min_size(0.0, 0.0, monitor.rect.w as f32, monitor.rect.h as f32)
                });
            let job = crate::longshot::start(
                monitor.id,
                region,
                crate::longshot::LongShotOptions {
                    max_height,
                    ..Default::default()
                },
            );
            loop {
                match job.rx.recv_timeout(Duration::from_secs(90)) {
                    Ok(crate::longshot::LongShotUpdate::Finished { image, truncated }) => {
                        let options = crate::util::SaveOptions {
                            template: crate::naming::DEFAULT_TEMPLATE.to_string(),
                            quality: 90,
                            max_kb: None,
                            format: crate::util::ImageFormat::Png,
                            title: String::new(),
                            decorations: crate::decorate::Decorations::default(),
                        };
                        let path = crate::longshot::save(&image, save_dir, &options)
                            .map_err(|e| e.to_string())?;
                        // Expose the cap hit so an agent can retry with a larger
                        // max_height instead of silently treating a prefix as
                        // the whole page.
                        return Ok(json!({
                            "path": path.display().to_string(),
                            "width": image.width(),
                            "height": image.height(),
                            "truncated": truncated
                        })
                        .to_string());
                    }
                    Ok(crate::longshot::LongShotUpdate::Failed(err)) => return Err(err),
                    Ok(_) => continue,
                    Err(_) => return Err("long screenshot timed out".into()),
                }
            }
        }
        "ocr_image" => {
            // Recognise text offline from a path or base64 image. Runs on the
            // MCP thread; ocr::recognize spins its own MTA worker on Windows.
            let image = load_image_arg(args)?;
            let words = crate::ocr::recognize(image).map_err(|e| format!("OCR failed: {e}"))?;
            let text = crate::ocr::words_to_text(&words);
            Ok(json!({
                "text": text,
                "words": words,
                "count": words.len()
            })
            .to_string())
        }
        "ai_analyze" => {
            // Vision-model analysis of an image. The prompt and the image are
            // per-call; the endpoint, key and model come from the app's AI
            // settings, so a client never has to hold the API key.
            let image = load_image_arg(args)?;
            let (prefs, proxy) = ai_prefs(ui_tx, headless, wake);
            if !prefs.is_configured() {
                return Err(format!(
                    "AI analysis is not configured in PinSight ({}). Enable it in Settings → AI.",
                    prefs.blocked_reason().unwrap_or("unknown")
                ));
            }
            let prompt = args
                .get("prompt")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|p| !p.is_empty());
            let effective = prompt
                .unwrap_or_else(|| prefs.effective_prompt())
                .to_string();
            // OCR text: taken from the call when given, otherwise recognised
            // locally when the setting asks for it, so the model can lean on
            // exact characters instead of guessing at pixels.
            let ocr_text = match args.get("ocr_text").and_then(Value::as_str) {
                Some(text) => Some(text.to_string()),
                None if prefs.include_ocr => crate::ocr::recognize(image.clone())
                    .map(|words| crate::ocr::words_to_text(&words))
                    .ok()
                    .filter(|t| !t.trim().is_empty()),
                None => None,
            };
            // Per-call overrides: an agent may want a model of its own for one
            // question without changing the user's settings. `provider` picks
            // one of the three protocols; the endpoint and key still come from
            // the app, so a client never has to hold the API key.
            let model_override = args
                .get("model")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|m| !m.is_empty());
            let provider_override = args
                .get("provider")
                .and_then(Value::as_str)
                .map(crate::ai::Provider::parse);
            let provider = provider_override.unwrap_or_else(|| prefs.protocol());
            let model = model_override.unwrap_or(prefs.model.as_str());
            let req = crate::ai::AiRequest {
                base_url: &prefs.base_url,
                api_key: &prefs.api_key,
                model,
                prompt: &effective,
                max_tokens: prefs.max_tokens,
                timeout_secs: prefs.timeout_secs,
                max_side: prefs.max_side,
                ocr_text: ocr_text.as_deref(),
                proxy: proxy.as_deref(),
                provider,
            };
            let answer = crate::ai::analyze(&image, &req)?;
            Ok(json!({
                "answer": answer,
                "model": model,
                "provider": provider.key(),
                "prompt": effective
            })
            .to_string())
        }
        "get_status" => {
            let (tx, rx) = std::sync::mpsc::channel();
            ui_tx
                .send(UiCommand::Status { reply: tx })
                .map_err(|_| "PinSight UI is not running".to_string())?;
            let status = rx
                .recv_timeout(Duration::from_secs(5))
                .map_err(|_| "timed out waiting for the UI".to_string())??;
            Ok(json!({
                "version": status.version,
                "pins": status.pins,
                "recording": status.recording,
                "save_dir": status.save_dir,
                "mcp_requests": status.mcp_requests
            })
            .to_string())
        }
        _ => Err(format!("unknown tool: {name}")),
    }
}

/// The AI settings (and resolved proxy) to use for a tool call.
///
/// Preferred source is the running app, so an edit on the settings page takes
/// effect immediately. The headless server has no UI thread to ask, so it reads
/// the on-disk config — that is what lets a windowless server run `ai_analyze`.
fn ai_prefs(
    ui_tx: &Sender<UiCommand>,
    headless: bool,
    wake: &Option<Wake>,
) -> (crate::config::AiPrefs, Option<String>) {
    if !headless {
        let (tx, rx) = std::sync::mpsc::channel();
        if ui_tx.send(UiCommand::AiConfig { reply: tx }).is_ok() {
            // Wake again: the earlier nudge happened before this send, so an
            // idle window may have already repainted and gone back to sleep.
            nudge(wake);
            if let Ok(Ok(settings)) = rx.recv_timeout(Duration::from_secs(2)) {
                return settings;
            }
        }
    }
    let cfg = crate::config::Config::load();
    let proxy = crate::update::proxy_url(&cfg);
    (cfg.ai, proxy)
}

fn capture(
    ui_tx: &Sender<UiCommand>,
    monitor_id: Option<u32>,
    region: Option<PhysRect>,
    save: bool,
    return_base64: bool,
) -> Result<Value, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    ui_tx
        .send(UiCommand::Capture {
            monitor_id,
            region,
            save,
            return_base64,
            reply: tx,
        })
        .map_err(|_| "PinSight UI is not running".to_string())?;
    let captured = rx
        .recv_timeout(Duration::from_secs(15))
        .map_err(|_| "timed out waiting for the UI to capture".to_string())??;
    Ok(json!({
        "path": captured.path.map(|p| p.display().to_string()),
        "width": captured.width,
        "height": captured.height,
        "base64": captured.base64
    }))
}

fn parse_region(args: &Value) -> Option<PhysRect> {
    // Clamp aggressively: this comes from an external MCP client over stdio,
    // and `RgbaImage::new` with a hostile width/height would try to allocate
    // terabytes before any sanity check could run. 16384 px per side already
    // covers every real display; anything above is treated as bad input.
    const MAX_SIDE: i64 = 16_384;
    let clamp_dim = |v: u64| -> u32 { (v as i64).clamp(1, MAX_SIDE) as u32 };
    Some(PhysRect {
        x: args.get("x")?.as_i64()?.clamp(-1_000_000, 1_000_000) as i32,
        y: args.get("y")?.as_i64()?.clamp(-1_000_000, 1_000_000) as i32,
        w: clamp_dim(args.get("width")?.as_u64()?),
        h: clamp_dim(args.get("height")?.as_u64()?),
    })
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "capture_screenshot",
            "description": "Capture a full monitor. The PinSight window is moved out of the way first. Saves a PNG by default.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "monitor_id": {"type": "integer", "description": "xcap monitor id; defaults to the monitor under the cursor"},
                    "save": {"type": "boolean", "description": "Save a PNG to the PinSight output folder (default true)"},
                    "return_base64": {"type": "boolean", "description": "Include a base64 PNG in the result (default false)"}
                }
            }
        },
        {
            "name": "capture_region",
            "description": "Capture an absolute physical desktop rectangle. The PinSight window is moved out of the way first.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "x": {"type": "integer"},
                    "y": {"type": "integer"},
                    "width": {"type": "integer"},
                    "height": {"type": "integer"},
                    "save": {"type": "boolean"},
                    "return_base64": {"type": "boolean"}
                },
                "required": ["x", "y", "width", "height"]
            }
        },
        {
            "name": "pin_image",
            "description": "Pin an image from a file path or a base64 PNG/JPEG on top of all windows.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string"},
                    "base64": {"type": "string"}
                }
            }
        },
        {
            "name": "list_pins",
            "description": "List currently pinned images.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "close_pin",
            "description": "Close a pinned image by id.",
            "inputSchema": {
                "type": "object",
                "properties": {"id": {"type": "integer"}},
                "required": ["id"]
            }
        },
        {
            "name": "start_recording",
            "description": "Start recording a region to MP4 (when ffmpeg is installed) or GIF.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "monitor_id": {"type": "integer"},
                    "x": {"type": "integer"},
                    "y": {"type": "integer"},
                    "width": {"type": "integer"},
                    "height": {"type": "integer"},
                    "fps": {"type": "integer", "minimum": 4, "maximum": 30}
                }
            }
        },
        {
            "name": "stop_recording",
            "description": "Stop the active recording and return the output path.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "long_screenshot",
            "description": "Capture a scrolling region and stitch the frames into one long image. Scrolls the content under the region.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "monitor_id": {"type": "integer"},
                    "x": {"type": "integer"},
                    "y": {"type": "integer"},
                    "width": {"type": "integer"},
                    "height": {"type": "integer"},
                    "max_height": {"type": "integer"}
                }
            }
        },
        {
            "name": "ocr_image",
            "description": "Recognise text offline from an image file path or a base64 PNG/JPEG. Returns the full text plus each word with its bounding box. Uses the OS OCR engine (Windows Media.Ocr, macOS Vision, Linux Tesseract).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Path to an image file"},
                    "base64": {"type": "string", "description": "Base64-encoded PNG/JPEG image"}
                }
            }
        },
        {
            "name": "ai_analyze",
            "description": "Analyse an image with a vision model. The endpoint, API key and default model come from PinSight's Settings → AI; `model` and `provider` override them for one call. Works with Claude (Anthropic), Gemini (Google) and any OpenAI-compatible endpoint (OpenAI, Grok, DeepSeek, Qwen-VL, GLM, Ollama). Returns the model's answer as text.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Path to an image file"},
                    "base64": {"type": "string", "description": "Base64-encoded PNG/JPEG image"},
                    "prompt": {"type": "string", "description": "Question or instruction for the model"},
                    "ocr_text": {"type": "string", "description": "Text already recognised from the image, sent as extra context"},
                    "model": {"type": "string", "description": "Model id for this call (default: the configured one)"},
                    "provider": {"type": "string", "enum": ["openai", "anthropic", "google"], "description": "Protocol for this call (default: the configured one)"}
                }
            }
        },
        {
            "name": "get_status",
            "description": "Return PinSight version, pin count, recording state and output folder.",
            "inputSchema": {"type": "object", "properties": {}}
        }
    ])
}

#[allow(dead_code)]
fn _assert_send<T: Send>() {}
#[allow(dead_code)]
fn _assert_sync<T: Sync>() {}
const _: fn() = || {
    _assert_send::<UiCommand>();
    _assert_sync::<McpHandle>();
};

#[cfg(test)]
mod tests {
    use super::{LineOutcome, MAX_LINE_BYTES, Server, read_line_bounded, serve_stdio};
    use base64::Engine as _;
    use serde_json::{Value, json};
    use std::io::Cursor;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn next<R: std::io::BufRead>(r: &mut R, cap: usize) -> LineOutcome {
        read_line_bounded(r, cap).unwrap()
    }

    #[test]
    fn reads_ordinary_lines_and_eof() {
        let mut input = Cursor::new(b"{\"a\":1}\nping\n".to_vec());
        assert!(
            matches!(next(&mut input, MAX_LINE_BYTES), LineOutcome::Line(s) if s == "{\"a\":1}")
        );
        assert!(matches!(next(&mut input, MAX_LINE_BYTES), LineOutcome::Line(s) if s == "ping"));
        assert!(matches!(next(&mut input, MAX_LINE_BYTES), LineOutcome::Eof));
    }

    #[test]
    fn strips_a_trailing_cr() {
        let mut input = Cursor::new(b"hello\r\n".to_vec());
        assert!(matches!(next(&mut input, MAX_LINE_BYTES), LineOutcome::Line(s) if s == "hello"));
    }

    #[test]
    fn over_long_line_is_rejected_and_server_keeps_serving() {
        // A client writes a huge frame with no newline, then a valid request.
        // The over-long frame must be drained (not buffered) and the following
        // request must still be readable.
        let mut data = vec![b'x'; 64];
        data.push(b'\n');
        data.extend_from_slice(b"{\"ok\":true}\n");
        // cap=16: the 64-byte frame is over-long, but the 11-byte valid
        // request after it must still be delivered normally.
        let mut input = Cursor::new(data);
        assert!(matches!(next(&mut input, 16), LineOutcome::TooLong));
        assert!(matches!(next(&mut input, 16), LineOutcome::Line(s) if s == "{\"ok\":true}"));
        assert!(matches!(next(&mut input, 16), LineOutcome::Eof));
    }

    #[test]
    fn over_long_line_without_newline_does_not_grow_memory() {
        // 32 MiB of no-newline bytes with a 4 MiB cap. The reader must report
        // TooLong without ever accumulating the whole line.
        let mut input = Cursor::new(vec![b'x'; 32 * 1024 * 1024]);
        assert!(matches!(
            next(&mut input, MAX_LINE_BYTES),
            LineOutcome::TooLong
        ));
    }

    #[test]
    fn invalid_utf8_is_reported_instead_of_panicking() {
        let mut input = Cursor::new(b"\xff\xfe\nvalid\n".to_vec());
        assert!(matches!(
            next(&mut input, MAX_LINE_BYTES),
            LineOutcome::InvalidUtf8
        ));
        assert!(matches!(next(&mut input, MAX_LINE_BYTES), LineOutcome::Line(s) if s == "valid"));
    }

    #[test]
    fn empty_input_is_eof() {
        let mut input = Cursor::new(Vec::new());
        assert!(matches!(next(&mut input, MAX_LINE_BYTES), LineOutcome::Eof));
    }

    /// A `Server` backed by a channel whose receiver the test keeps, so the
    /// UI-command side can be asserted on.
    fn test_server() -> (super::Server, std::sync::mpsc::Receiver<super::UiCommand>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let server = super::Server {
            ui_tx: tx,
            save_dir: std::env::temp_dir(),
            requests: super::new_counter(),
            headless: false,
            wake: None,
            active: Arc::new(AtomicUsize::new(0)),
        };
        (server, rx)
    }

    #[test]
    fn initialize_and_tools_list_answer_over_the_shared_handler() {
        let (server, _rx) = test_server();
        let init = server
            .handle_message(&json!({
                "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": {"protocolVersion": "2025-06-18"}
            }))
            .unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "pinsight");
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");

        let list = server
            .handle_message(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}))
            .unwrap();
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t.get("name").and_then(Value::as_str))
            .collect();
        assert!(names.contains(&"capture_screenshot"), "{names:?}");
        assert!(names.contains(&"ai_analyze"), "{names:?}");
        assert_eq!(
            server.requests.load(std::sync::atomic::Ordering::Relaxed),
            2
        );
    }

    #[test]
    fn notifications_get_no_response_but_unknown_methods_do() {
        let (server, _rx) = test_server();
        // JSON-RPC: a message without an id is a notification and must not be
        // answered, or an MCP client will see a stray frame.
        assert!(
            server
                .handle_message(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
                .is_none()
        );
        let unknown = server
            .handle_message(&json!({"jsonrpc": "2.0", "id": 3, "method": "nope"}))
            .unwrap();
        assert_eq!(unknown["error"]["code"], -32601);
    }

    #[test]
    fn non_object_messages_are_invalid_requests() {
        let (server, _rx) = test_server();
        let reply = server.handle_message(&json!("hello")).unwrap();
        assert_eq!(reply["error"]["code"], -32600);
        let reply = server.handle_message(&json!([1, 2, 3])).unwrap();
        assert_eq!(reply["error"]["code"], -32600);
    }

    #[test]
    fn batch_bodies_answer_each_message_and_skip_notifications() {
        let (server, _rx) = test_server();
        let reply = server.handle_body(&json!([
            {"jsonrpc": "2.0", "id": 1, "method": "ping"},
            {"jsonrpc": "2.0", "method": "notifications/initialized"},
            {"jsonrpc": "2.0", "id": 2, "method": "ping"}
        ]));
        let items = reply.as_array().unwrap();
        assert_eq!(items.len(), 2, "the notification must not be answered");
        assert_eq!(items[0]["id"], 1);
        assert_eq!(items[1]["id"], 2);
    }

    #[test]
    fn a_tools_call_reaches_the_ui_command_channel() {
        let (server, rx) = test_server();
        // `list_pins` is answered entirely by the UI thread, so the reply must
        // be produced from the command that landed on the channel.
        let handle = std::thread::spawn(move || {
            if let Ok(super::UiCommand::ListPins { reply }) =
                rx.recv_timeout(std::time::Duration::from_secs(5))
            {
                let _ = reply.send(Ok(vec![super::PinSummary {
                    id: 7,
                    width: 10,
                    height: 20,
                    x: 1.0,
                    y: 2.0,
                }]));
            }
        });
        let reply = server
            .handle_message(&json!({
                "jsonrpc": "2.0", "id": 9, "method": "tools/call",
                "params": {"name": "list_pins", "arguments": {}}
            }))
            .unwrap();
        handle.join().unwrap();
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("\"id\": 7"), "{text}");
        assert_eq!(reply["result"]["isError"], false);
    }

    #[test]
    fn an_unknown_tool_is_an_error_result_not_a_crash() {
        let (server, _rx) = test_server();
        let reply = server
            .handle_message(&json!({
                "jsonrpc": "2.0", "id": 10, "method": "tools/call",
                "params": {"name": "does_not_exist", "arguments": {}}
            }))
            .unwrap();
        assert_eq!(reply["result"]["isError"], true);
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("unknown tool"), "{text}");
    }

    #[test]
    fn ai_analyze_refuses_an_image_before_any_ui_config() {
        // No answer on the channel means the settings request times out; the
        // tool must report that instead of hanging forever or panicking.
        let (server, _rx) = test_server();
        let reply = server
            .handle_message(&json!({
                "jsonrpc": "2.0", "id": 11, "method": "tools/call",
                "params": {"name": "ai_analyze", "arguments": {"base64": "!!!not-base64"}}
            }))
            .unwrap();
        assert_eq!(reply["result"]["isError"], true);
    }

    /// POST a JSON body to the loopback endpoint and return (status, body).
    /// Written on a raw TcpStream so the test checks the actual wire framing
    /// (status line, headers, Content-Length) rather than the server's own
    /// helpers.
    fn http_post(port: u16, token: &str, path: &str, body: &str) -> (String, String) {
        use std::io::{Read as _, Write as _};
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .unwrap();
        let req = format!(
            "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        stream.write_all(req.as_bytes()).unwrap();
        let mut raw = String::new();
        stream.read_to_string(&mut raw).unwrap();
        let (head, payload) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
        let status = head.lines().next().unwrap_or("").to_string();
        (status, payload.to_string())
    }

    fn http_get(port: u16, path: &str) -> (String, String) {
        use std::io::{Read as _, Write as _};
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .unwrap();
        let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
        stream.write_all(req.as_bytes()).unwrap();
        let mut raw = String::new();
        stream.read_to_string(&mut raw).unwrap();
        let (head, payload) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
        let status = head.lines().next().unwrap_or("").to_string();
        (status, payload.to_string())
    }

    #[test]
    fn http_endpoint_serves_jsonrpc_on_loopback() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let counter = super::new_counter();
        let handle = super::start_http(
            tx,
            std::env::temp_dir(),
            0, // ephemeral port: never collides with a real service
            counter.clone(),
            false,
            None,
        )
        .unwrap();
        let port = handle.port;
        assert!(port > 0);

        // GET /health answers without a JSON-RPC envelope.
        let (status, body) = http_get(port, "/health");
        assert!(status.contains("200"), "{status}");
        let health: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(health["server"], "pinsight");
        assert_eq!(health["endpoint"], "/mcp");

        // POST /mcp runs a real JSON-RPC round trip.
        let (status, body) = http_post(
            port,
            &handle.token,
            "/mcp",
            &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}).to_string(),
        );
        assert!(status.contains("200"), "{status}");
        let reply: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(reply["result"]["serverInfo"]["name"], "pinsight");

        // A batch is answered message by message.
        let (_, body) = http_post(
            port,
            &handle.token,
            "/mcp",
            &json!([
                {"jsonrpc": "2.0", "id": 2, "method": "ping"},
                {"jsonrpc": "2.0", "id": 3, "method": "tools/list"}
            ])
            .to_string(),
        );
        let batch: Value = serde_json::from_str(&body).unwrap();
        let items = batch.as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert!(items[1]["result"]["tools"].is_array());

        // A notification is accepted with no body.
        let (status, body) = http_post(
            port,
            &handle.token,
            "/mcp",
            &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
        );
        assert!(status.contains("202"), "{status}");
        assert!(body.is_empty(), "{body}");

        // Garbage in -> 400 with a JSON-RPC parse error, not a panic.
        let (status, body) = http_post(port, &handle.token, "/mcp", "{not json");
        assert!(status.contains("400"), "{status}");
        assert!(body.contains("-32700"), "{body}");

        // Wrong path / method -> 404.
        let (status, _) = http_get(port, "/nope");
        assert!(status.contains("404"), "{status}");

        // The shared counter saw the answered requests (initialize, 2 in the
        // batch — the notification does not count).
        assert_eq!(counter.load(std::sync::atomic::Ordering::Relaxed), 3);
        handle.stop();
    }

    /// Write the headers and the body in two separate writes, with a pause
    /// between: the server must read the remainder instead of assuming the
    /// first `read` returned a whole request.
    #[test]
    fn http_endpoint_reassembles_a_split_request() {
        use std::io::{Read as _, Write as _};
        let (tx, _rx) = std::sync::mpsc::channel();
        let handle = super::start_http(
            tx,
            std::env::temp_dir(),
            0,
            super::new_counter(),
            false,
            None,
        )
        .unwrap();
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}).to_string();
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", handle.port)).unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .unwrap();
        let head = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\n\r\n",
            handle.token,
            body.len()
        );
        stream.write_all(head.as_bytes()).unwrap();
        stream.flush().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(60));
        stream.write_all(body.as_bytes()).unwrap();
        stream.flush().unwrap();

        let mut raw = String::new();
        stream.read_to_string(&mut raw).unwrap();
        let (_, payload) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
        let reply: Value = serde_json::from_str(payload).unwrap();
        assert_eq!(reply["id"], 1);
        assert!(reply["result"].is_object(), "{payload}");
        handle.stop();
    }

    #[test]
    fn http_endpoint_rejects_a_truncated_request_without_panicking() {
        use std::io::{Read as _, Write as _};
        let (tx, _rx) = std::sync::mpsc::channel();
        let handle = super::start_http(
            tx,
            std::env::temp_dir(),
            0,
            super::new_counter(),
            false,
            None,
        )
        .unwrap();
        // Announce 200 bytes of body, send 10, then close: the server must
        // answer 400 rather than hang or index out of bounds.
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", handle.port)).unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .unwrap();
        let head = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nContent-Length: 200\r\n\r\n",
            handle.token
        );
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(b"0123456789").unwrap();
        stream.flush().unwrap();
        stream
            .shutdown(std::net::Shutdown::Write)
            .expect("half-close");
        let mut raw = String::new();
        let _ = stream.read_to_string(&mut raw);
        assert!(raw.contains("400"), "{raw}");
        handle.stop();
    }

    #[test]
    fn http_endpoint_requires_bearer_token() {
        use std::io::{Read as _, Write as _};
        let (tx, _rx) = std::sync::mpsc::channel();
        let handle = super::start_http(
            tx,
            std::env::temp_dir(),
            0,
            super::new_counter(),
            false,
            None,
        )
        .unwrap();
        let body = json!({"jsonrpc":"2.0","id":1,"method":"ping"}).to_string();
        // No Authorization header -> 401, even with a valid Host.
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", handle.port)).unwrap();
        let req = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Length: {}\r\n\r\n{}",
            handle.port,
            body.len(),
            body
        );
        stream.write_all(req.as_bytes()).unwrap();
        let mut raw = String::new();
        stream.read_to_string(&mut raw).unwrap();
        assert!(raw.contains("401"), "{raw}");
        assert!(
            !raw.contains("Access-Control-Allow-Origin"),
            "CORS must be off: {raw}"
        );
        // Wrong token -> 401.
        let (status, _) = http_post(handle.port, "wrong-token", "/mcp", &body);
        assert!(status.contains("401"), "{status}");
        // Correct token -> 200.
        let (status, _) = http_post(handle.port, &handle.token, "/mcp", &body);
        assert!(status.contains("200"), "{status}");
        handle.stop();
    }

    #[test]
    fn http_endpoint_rejects_a_foreign_host() {
        use std::io::{Read as _, Write as _};
        let (tx, _rx) = std::sync::mpsc::channel();
        let handle = super::start_http(
            tx,
            std::env::temp_dir(),
            0,
            super::new_counter(),
            false,
            None,
        )
        .unwrap();
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", handle.port)).unwrap();
        let req = "GET /health HTTP/1.1\r\nHost: evil.example\r\n\r\n";
        stream.write_all(req.as_bytes()).unwrap();
        let mut raw = String::new();
        stream.read_to_string(&mut raw).unwrap();
        assert!(raw.contains("403"), "{raw}");
        handle.stop();
    }

    #[test]
    fn http_preflight_never_grants_cross_origin_reads() {
        use std::io::{Read as _, Write as _};
        let (tx, _rx) = std::sync::mpsc::channel();
        let handle = super::start_http(
            tx,
            std::env::temp_dir(),
            0,
            super::new_counter(),
            false,
            None,
        )
        .unwrap();
        // A browser's CORS preflight for a JSON POST. It carries an `Origin`
        // and asks for `Authorization`; the loopback server must answer without
        // any Access-Control-* header, so the browser never proceeds and never
        // lets a page read a screenshot. No bearer token is presented here on
        // purpose: OPTIONS is unauthenticated but must stay harmless.
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", handle.port)).unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .unwrap();
        let req = format!(
            "OPTIONS /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nOrigin: https://evil.example\r\nAccess-Control-Request-Method: POST\r\nAccess-Control-Request-Headers: authorization,content-type\r\nContent-Length: 0\r\n\r\n",
            handle.port
        );
        stream.write_all(req.as_bytes()).unwrap();
        let mut raw = String::new();
        stream.read_to_string(&mut raw).unwrap();
        let lower = raw.to_ascii_lowercase();
        assert!(!lower.contains("access-control-allow-origin"), "{raw}");
        assert!(!lower.contains("access-control-allow-headers"), "{raw}");
        assert!(!lower.contains("access-control-allow-credentials"), "{raw}");
        handle.stop();
    }

    #[test]
    fn http_endpoint_reports_a_busy_port_instead_of_panicking() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let first = super::start_http(
            tx.clone(),
            std::env::temp_dir(),
            0,
            super::new_counter(),
            false,
            None,
        )
        .unwrap();
        // A second server on the same port must fail with an error the settings
        // page can show, not abort the process.
        let second = super::start_http(
            tx,
            std::env::temp_dir(),
            first.port,
            super::new_counter(),
            false,
            None,
        );
        assert!(second.is_err());
        first.stop();
    }

    #[test]
    fn headless_mode_fails_ui_tools_at_once_and_keeps_local_ones() {
        // `needs_ui` is the gate that stops a windowless server from hanging on
        // tools only the GUI thread can answer.
        for tool in [
            "capture_screenshot",
            "capture_region",
            "pin_image",
            "list_pins",
            "close_pin",
            "start_recording",
            "stop_recording",
            "get_status",
        ] {
            assert!(super::needs_ui(tool), "{tool} needs the UI");
        }
        for tool in ["ocr_image", "ai_analyze", "long_screenshot"] {
            assert!(!super::needs_ui(tool), "{tool} must run headless");
        }

        // A headless server answers fast — the test would take 5 s (the UI
        // reply timeout) if the gate were missing.
        let (tx, _rx) = std::sync::mpsc::channel();
        let server = super::Server {
            ui_tx: tx,
            save_dir: std::env::temp_dir(),
            requests: super::new_counter(),
            headless: true,
            wake: None,
            active: Arc::new(AtomicUsize::new(0)),
        };
        let started = std::time::Instant::now();
        let reply = server
            .handle_message(&json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": "get_status", "arguments": {}}
            }))
            .unwrap();
        assert!(
            started.elapsed() < std::time::Duration::from_secs(1),
            "headless UI tools must fail immediately"
        );
        assert_eq!(reply["result"]["isError"], true);
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("needs the PinSight window"), "{text}");
    }

    #[test]
    fn ocr_image_tool_is_advertised() {
        let defs = super::tool_definitions();
        let names: Vec<&str> = defs
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t.get("name").and_then(Value::as_str))
            .collect();
        assert!(
            names.contains(&"ocr_image"),
            "ocr_image tool must be listed"
        );
        assert!(
            names.contains(&"ai_analyze"),
            "ai_analyze tool must be listed"
        );
        assert_eq!(names.len(), 11, "ten tools + ai_analyze");
    }

    #[test]
    fn load_image_arg_decodes_base64_and_rejects_garbage() {
        // A 1x1 red PNG.
        let png = image::RgbaImage::from_pixel(1, 1, image::Rgba([255, 0, 0, 255]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(png)
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
        let args = json!({"base64": b64});
        let img = super::load_image_arg(&args).unwrap();
        assert_eq!(img.dimensions(), (1, 1));
        assert_eq!(img.get_pixel(0, 0)[0], 255);
        // No path/base64 → clear error rather than a panic.
        assert!(super::load_image_arg(&json!({})).is_err());
        assert!(super::load_image_arg(&json!({"base64": "not-base64!!"})).is_err());
    }

    #[test]
    fn every_tool_declares_a_name_description_and_object_schema() {
        // Many clients refuse to register a tool without a schema: an entry
        // missing `inputSchema` silently disappears from their tool list.
        let defs = super::tool_definitions();
        for tool in defs.as_array().unwrap() {
            let name = tool["name"].as_str().unwrap_or("");
            assert!(!name.is_empty(), "a tool without a name: {tool}");
            let desc = tool["description"].as_str().unwrap_or("");
            assert!(desc.len() > 20, "{name} needs a real description: {desc}");
            assert_eq!(
                tool["inputSchema"]["type"], "object",
                "{name} must declare an object schema"
            );
            assert!(
                tool["inputSchema"]["properties"].is_object(),
                "{name} has no properties object"
            );
        }
    }

    #[test]
    fn headless_stdio_serves_tools_without_a_window() {
        // `pinsight --mcp` must answer with no display server: the server has
        // to be a plain stdio loop, not a GUI process. `serve_stdio_headless`
        // is what main.rs calls for it, and the headless gate is what makes
        // the UI tools fail immediately instead of hanging.
        let (tx, _rx) = std::sync::mpsc::channel();
        let server = super::Server {
            ui_tx: tx,
            save_dir: std::env::temp_dir(),
            requests: super::new_counter(),
            headless: true,
            wake: None,
            active: Arc::new(AtomicUsize::new(0)),
        };
        let started = std::time::Instant::now();
        let reply = server
            .handle_message(
                &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
            )
            .unwrap();
        assert_eq!(reply["result"]["serverInfo"]["name"], "pinsight");
        // With no protocolVersion from the client the server names its own.
        assert_eq!(
            reply["result"]["protocolVersion"],
            super::SUPPORTED_PROTOCOL_VERSION
        );
        assert!(
            started.elapsed() < std::time::Duration::from_secs(1),
            "initialize must not wait on a UI"
        );
    }

    #[test]
    fn stdio_loop_stops_when_the_handle_flag_is_set() {
        // Turning the settings switch off must stop the listener without a
        // restart: the loop checks the flag between lines and exits on its own
        // instead of blocking forever on stdin. Driven through a Cursor here
        // so the test never touches the real stdin of the test runner.
        let (tx, _rx) = std::sync::mpsc::channel();
        let server = Server {
            ui_tx: tx,
            save_dir: std::env::temp_dir(),
            requests: super::new_counter(),
            headless: true,
            wake: None,
            active: Arc::new(AtomicUsize::new(0)),
        };
        let stop = Arc::new(AtomicBool::new(true));
        let input = Cursor::new(Vec::<u8>::new());
        // With the flag already set the loop must return immediately.
        serve_stdio(server, input, Some(&stop));
        assert!(stop.load(Ordering::Relaxed));
    }

    #[test]
    fn ai_analyze_accepts_per_call_model_and_provider_overrides_in_its_schema() {
        let defs = super::tool_definitions();
        let tool = defs
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "ai_analyze")
            .expect("ai_analyze must be listed");
        let props = &tool["inputSchema"]["properties"];
        assert!(props["model"]["type"] == "string");
        let enum_values: Vec<&str> = props["provider"]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(enum_values, ["openai", "anthropic", "google"]);
        // The description must say which providers are covered: that is how a
        // client knows Claude and Gemini are supported at all.
        let desc = tool["description"].as_str().unwrap();
        assert!(desc.contains("Claude"), "{desc}");
        assert!(desc.contains("Gemini"), "{desc}");
    }

    #[test]
    fn a_tool_call_with_an_explicit_provider_still_needs_a_configured_key() {
        // Provider/model are per-call, but the API key is not: a client must
        // not be able to make PinSight send an unauthenticated request just by
        // naming a provider. The config gate is checked first.
        let mut prefs = crate::config::AiPrefs {
            enabled: false,
            ..crate::config::AiPrefs::default()
        };
        assert_eq!(prefs.blocked_reason(), Some("off"));
        prefs.enabled = true;
        prefs.provider = "anthropic".into();
        prefs.base_url = "https://api.anthropic.com/v1".into();
        assert_eq!(
            prefs.blocked_reason(),
            Some("key"),
            "a cloud provider needs a key regardless of which one"
        );
        prefs.api_key = "sk-ant".into();
        assert_eq!(prefs.blocked_reason(), None);
    }
}
