//! Loopback HTTP API exposed to agents while a run is live.
//!
//! Binds only a loopback address and requires `Authorization: Bearer <token>`; the URL and a
//! random token are written to `<data>/orchestration/api.json` with mode 0600. JSON bodies, capped
//! at 512 KiB, one request per connection.
//!
//! Routes:
//! - `GET /health`
//! - `GET /runs`
//! - `GET /runs/latest`
//! - `GET /runs/<id>` — full run state
//! - `GET /runs/<id>/inbox?agent=<id>&peek=1`
//! - `POST /runs/<id>/send` `{from,to,kind?,subject?,body?,task?}`
//! - `POST /runs/<id>/done` `{task,status?,summary?}`
//! - `POST /runs/<id>/gate` `{task,approved,note?}`
//! - `POST /runs/<id>/cancel` `{task?}`
//! - `POST /runs` `{goal,repo?,base?,plan?}` — start a run from a plan object

use lumen_common::percent::decode_lossy;
use lumen_common::secrets::constant_time_eq;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::actor::{Action, Actor, Caller};
use crate::error::OrchestrationError;
use crate::model::{MessageKind, OrchestrationConfig, Plan};
use crate::runtime::{Orchestrator, Outgoing};
use crate::store::{ApiEndpoint, Store, secure_token};

const MAX_REQUEST_BYTES: usize = 512 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(5);
/// A whole request (head and body) must arrive within this time, however slowly it trickles.
const REQUEST_DEADLINE: Duration = Duration::from_secs(10);
/// Connections served at once; further ones get 503.
/// How often finished agents are applied between requests.
const APPLY_INTERVAL: Duration = Duration::from_millis(200);
/// The header an agent sends its dispatch key in.
const PROOF_HEADER: &str = "x-lumen-dispatch-proof";
const MAX_CONNECTIONS: usize = 16;

/// A running loopback server.
pub struct ServerHandle {
    pub addr: SocketAddr,
    pub token: String,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
    store: Store,
}

impl std::fmt::Debug for ServerHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerHandle")
            .field("addr", &self.addr)
            .field("token", &"<redacted>")
            .finish()
    }
}

impl ServerHandle {
    /// Base URL of the API, without the token.
    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// Stop accepting requests and remove `api.json`.
    pub fn shutdown(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(200));
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
        self.store.clear_api_endpoint();
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(200));
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Start the loopback API on `bind:port` (port 0 picks a free port).
pub fn start_server(data_dir: &Path, bind: &str, port: u16) -> Result<ServerHandle, String> {
    let host = bind.trim();
    let loopback = matches!(host, "127.0.0.1" | "::1" | "localhost");
    if !loopback {
        return Err(
            "orchestration API only binds a loopback address (127.0.0.1 or ::1)".to_owned(),
        );
    }
    let store = Store::new(data_dir);
    let listener = TcpListener::bind((host, port))
        .map_err(|err| format!("cannot bind {host}:{port}: {err}"))?;
    let addr = listener
        .local_addr()
        .map_err(|err| format!("cannot read bound address: {err}"))?;
    let token = secure_token();
    store.write_api_endpoint(&ApiEndpoint {
        url: format!("http://{addr}"),
        token: token.clone(),
    })?;
    let stop = Arc::new(AtomicBool::new(false));
    let state = Arc::new(ServerState {
        orchestrator: Mutex::new(Orchestrator::open(data_dir)),
        token: token.clone(),
        data_dir: data_dir.to_path_buf(),
    });
    let thread_stop = Arc::clone(&stop);
    // What a report or an answer started is collected without waiting for another request.
    let applying = Arc::downgrade(&state);
    let apply_stop = Arc::clone(&stop);
    thread::spawn(move || {
        while !apply_stop.load(Ordering::SeqCst) {
            let Some(state) = applying.upgrade() else {
                break;
            };
            if let Ok(mut orchestrator) = state.orchestrator.lock() {
                // What could not be applied stays queued for the next round.
                let _ = orchestrator.advance();
            }
            drop(state);
            thread::sleep(APPLY_INTERVAL);
        }
    });
    let active = Arc::new(AtomicUsize::new(0));
    let join = thread::spawn(move || {
        for stream in listener.incoming() {
            if thread_stop.load(Ordering::SeqCst) {
                break;
            }
            let Ok(mut stream) = stream else {
                continue;
            };
            if active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                active.fetch_sub(1, Ordering::SeqCst);
                let _ = write_response(&mut stream, Response::err(503, "too many connections"));
                continue;
            }
            let state = Arc::clone(&state);
            // The slot is released when the closure drops, also if the thread cannot start.
            let slot = ConnectionSlot(Arc::clone(&active));
            let _ = thread::Builder::new()
                .name("orchestration-conn".to_owned())
                .spawn(move || {
                    let _slot = slot;
                    let _ = handle_connection(&mut stream, &state);
                });
        }
    });
    Ok(ServerHandle {
        addr,
        token,
        stop,
        join: Some(join),
        store,
    })
}

struct ConnectionSlot(Arc<AtomicUsize>);

impl Drop for ConnectionSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

struct ServerState {
    orchestrator: Mutex<Orchestrator>,
    token: String,
    data_dir: std::path::PathBuf,
}

fn handle_connection(stream: &mut TcpStream, state: &ServerState) -> Result<(), String> {
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let request = read_request(stream)?;
    let response = if !host_is_loopback(&request) {
        Response::err(403, "the Host header must name a loopback address")
    } else {
        match authorize(&request, &state.token) {
            Err(response) => response,
            Ok(()) => route(&request, state),
        }
    };
    write_response(stream, response)
}

/// Refuse requests whose `Host` names anything but a loopback address (DNS rebinding). A request
/// without a `Host` header (HTTP/1.0) is let through to the token check.
fn host_is_loopback(request: &Request) -> bool {
    let Some((_, host)) = request.headers.iter().find(|(key, _)| key == "host") else {
        return true;
    };
    let name = if let Some(rest) = host.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        host.split(':').next().unwrap_or("")
    };
    matches!(
        name.to_ascii_lowercase().as_str(),
        "127.0.0.1" | "::1" | "localhost"
    )
}

struct Request {
    method: String,
    path: String,
    query: Vec<(String, String)>,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

struct Response {
    status: u16,
    body: Value,
}

impl Response {
    fn ok(body: Value) -> Self {
        Self { status: 200, body }
    }

    fn err(status: u16, message: impl Into<String>) -> Self {
        Self {
            status,
            body: json!({"error": message.into()}),
        }
    }
}

/// Read into `chunk`, bounded by the time left before `deadline` rather than per read.
fn read_before(
    stream: &mut TcpStream,
    chunk: &mut [u8],
    deadline: Instant,
) -> Result<usize, String> {
    let left = deadline
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
        .ok_or("request timed out")?;
    let _ = stream.set_read_timeout(Some(left.min(IO_TIMEOUT)));
    stream
        .read(chunk)
        .map_err(|err| format!("read failed: {err}"))
}

fn read_request(stream: &mut TcpStream) -> Result<Request, String> {
    let deadline = Instant::now() + REQUEST_DEADLINE;
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 4096];
    let header_end = loop {
        let read = read_before(stream, &mut chunk, deadline)?;
        if read == 0 {
            return Err("connection closed".to_owned());
        }
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.len() > MAX_REQUEST_BYTES + 8192 {
            return Err("request too large".to_owned());
        }
        if let Some(pos) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break pos + 4;
        }
    };
    let head = String::from_utf8_lossy(&buffer[..header_end]).into_owned();
    let mut lines = head.split("\r\n");
    let first = lines.next().ok_or("empty request")?;
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_ascii_uppercase();
    let target = parts.next().unwrap_or("").to_owned();
    let (path, query) = split_target(&target);
    let mut headers = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((key, value)) = line.split_once(':') {
            headers.push((key.trim().to_ascii_lowercase(), value.trim().to_owned()));
        }
    }
    let length = headers
        .iter()
        .find(|(key, _)| key == "content-length")
        .and_then(|(_, value)| value.parse::<usize>().ok())
        .unwrap_or(0);
    if length > MAX_REQUEST_BYTES {
        return Err("request body too large".to_owned());
    }
    while buffer.len() < header_end + length {
        let read = read_before(stream, &mut chunk, deadline)?;
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
    let end = (header_end + length).min(buffer.len());
    let body = buffer[header_end..end].to_vec();
    Ok(Request {
        method,
        path,
        query,
        headers,
        body,
    })
}

fn split_target(target: &str) -> (String, Vec<(String, String)>) {
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path, query),
        None => (target, ""),
    };
    let pairs = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((key, value)) => (decode_lossy(key, true), decode_lossy(value, true)),
            None => (decode_lossy(pair, true), String::new()),
        })
        .collect();
    (decode_lossy(path, true), pairs)
}

fn authorize(request: &Request, token: &str) -> Result<(), Response> {
    if request.method == "GET" && request.path == "/health" {
        return Ok(());
    }
    let header = request
        .headers
        .iter()
        .find(|(key, _)| key == "authorization")
        .map(|(_, value)| value.as_str())
        .unwrap_or("");
    let presented = header.strip_prefix("Bearer ").unwrap_or("");
    if !presented.is_empty() && constant_time_eq(presented.as_bytes(), token.as_bytes()) {
        Ok(())
    } else {
        Err(Response::err(401, "missing or invalid bearer token"))
    }
}

/// The HTTP status that goes with an engine error.
fn http_status(err: OrchestrationError) -> (u16, String) {
    let code = match &err {
        OrchestrationError::NotFound(_) => 404,
        OrchestrationError::Invalid(_) => 400,
        OrchestrationError::Busy(_) => 503,
        OrchestrationError::Io { .. }
        | OrchestrationError::Full(_)
        | OrchestrationError::Corrupt(_) => 500,
        OrchestrationError::Newer(_) => 409,
        OrchestrationError::Untrusted(_) | OrchestrationError::Refused(_) => 403,
    };
    (code, err.to_string())
}

#[allow(
    clippy::too_many_lines,
    reason = "one arm per route keeps the HTTP table in one place"
)]
fn route(request: &Request, state: &ServerState) -> Response {
    let segments: Vec<&str> = request
        .path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    if request.method == "POST"
        && let Err(response) = permit(request, state, segments.as_slice())
    {
        return response;
    }
    match (request.method.as_str(), segments.as_slice()) {
        ("GET", ["health"]) => Response::ok(json!({"ok": true, "service": "lumen-orchestration"})),
        ("GET", ["runs"]) => {
            let store = Store::new(&state.data_dir);
            match store.list_runs() {
                Ok(runs) => Response::ok(json!({"runs": runs})),
                Err(err) => Response::err(500, err.to_string()),
            }
        }
        ("GET", ["runs", "latest"]) => {
            let store = Store::new(&state.data_dir);
            match store.latest_run_id() {
                Ok(Some(id)) => Response::ok(json!({"run": id})),
                Ok(None) => Response::err(404, "no runs yet"),
                Err(err) => Response::err(500, err.to_string()),
            }
        }
        ("GET", ["runs", id]) => with_orchestrator(state, |orch| {
            let run = orch.run(id).map_err(http_status)?;
            Ok(json!(run))
        }),
        ("GET", ["runs", id, "inbox"]) => {
            let agent = query_value(&request.query, "agent").unwrap_or_default();
            let peek = query_value(&request.query, "peek").is_some_and(|value| value != "0");
            let proof = request
                .headers
                .iter()
                .find(|(name, _)| name == PROOF_HEADER)
                .map(|(_, value)| value.clone());
            with_orchestrator(state, |orch| {
                orch.allow(&Caller::api(proof), Some(id), Action::ReadInbox { agent })
                    .map_err(http_status)?;
                let messages = orch.inbox(id, agent, peek).map_err(http_status)?;
                Ok(json!({"messages": messages}))
            })
        }
        ("POST", ["runs", id, "send"]) => {
            let body = match json_body(request) {
                Ok(body) => body,
                Err(err) => return Response::err(400, err),
            };
            let from = string_field(&body, "from");
            let to = string_field(&body, "to");
            let kind = MessageKind::parse(&string_field(&body, "kind"));
            let subject = string_field(&body, "subject");
            let text = string_field(&body, "body");
            let task = body.get("task").and_then(Value::as_str).map(str::to_owned);
            with_orchestrator(state, |orch| {
                let message = orch
                    .post(
                        id,
                        Outgoing {
                            from: &from,
                            to: &to,
                            kind,
                            subject: &subject,
                            body: &text,
                            task_id: task.as_deref(),
                            reply_to: body.get("reply_to").and_then(Value::as_str),
                            key: body.get("key").and_then(Value::as_str),
                        },
                    )
                    .map_err(http_status)?;
                Ok(json!(message))
            })
        }
        ("POST", ["runs", id, "done"]) => {
            let body = match json_body(request) {
                Ok(body) => body,
                Err(err) => return Response::err(400, err),
            };
            let task = string_field(&body, "task");
            let status = string_field(&body, "status");
            let ok = !matches!(
                status.trim().to_ascii_lowercase().as_str(),
                "failed" | "error" | "fail"
            );
            let summary = body
                .get("summary")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let dispatch = body
                .get("dispatch")
                .and_then(Value::as_str)
                .map(str::to_owned);
            with_orchestrator(state, |orch| {
                let (run, next) = orch
                    .record_done_from(id, &task, dispatch.as_deref(), ok, summary.as_deref())
                    .map_err(http_status)?;
                let run = match next {
                    Some(next) => orch.take_up(next).map_err(http_status)?,
                    None => run,
                };
                Ok(json!(run))
            })
        }
        ("POST", ["runs", id, "gate"]) => {
            let body = match json_body(request) {
                Ok(body) => body,
                Err(err) => return Response::err(400, err),
            };
            let task = string_field(&body, "task");
            let approved = body
                .get("approved")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let note = body.get("note").and_then(Value::as_str).map(str::to_owned);
            with_orchestrator(state, |orch| {
                let (run, next) = orch
                    .record_gate(id, &task, approved, note.as_deref())
                    .map_err(http_status)?;
                let run = match next {
                    Some(next) => orch.take_up(next).map_err(http_status)?,
                    None => run,
                };
                Ok(json!(run))
            })
        }
        ("GET", ["runs", id, "permissions"]) => with_orchestrator(state, |orch| {
            let run = orch.run(id).map_err(http_status)?;
            Ok(json!({"permissions": run.permissions}))
        }),
        ("POST", ["runs", id, "permissions"]) => {
            let body = match json_body(request) {
                Ok(body) => body,
                Err(err) => return Response::err(400, err),
            };
            let task = string_field(&body, "task");
            let action = string_field(&body, "action");
            let reason = string_field(&body, "reason");
            with_orchestrator(state, |orch| {
                let request = orch
                    .request_permission(id, &task, &action, &reason)
                    .map_err(http_status)?;
                Ok(json!(request))
            })
        }
        ("POST", ["runs", id, "permissions", permission]) => {
            let body = match json_body(request) {
                Ok(body) => body,
                Err(err) => return Response::err(400, err),
            };
            let allow = body.get("allow").and_then(Value::as_bool).unwrap_or(false);
            let reason = string_field(&body, "reason");
            // HTTP callers are agents, so they answer as the coordinator.
            with_orchestrator(state, |orch| {
                let request = orch
                    .decide_permission(
                        id,
                        permission,
                        allow,
                        crate::model::Decider::Coordinator,
                        &reason,
                    )
                    .map_err(http_status)?;
                Ok(json!(request))
            })
        }
        ("POST", ["runs", id, "cancel"]) => {
            let body = json_body(request).unwrap_or_else(|_| json!({}));
            let task = body.get("task").and_then(Value::as_str).map(str::to_owned);
            with_orchestrator(state, |orch| {
                let run = orch.cancel(id, task.as_deref()).map_err(http_status)?;
                Ok(json!(run))
            })
        }
        ("POST", ["runs"]) => {
            let body = match json_body(request) {
                Ok(body) => body,
                Err(err) => return Response::err(400, err),
            };
            let goal = string_field(&body, "goal");
            let repo = body
                .get("repo")
                .and_then(Value::as_str)
                .map(std::path::PathBuf::from);
            let base = body.get("base").and_then(Value::as_str).map(str::to_owned);
            let plan = match body.get("plan") {
                Some(plan) => match serde_json::from_value::<Plan>(plan.clone()) {
                    Ok(plan) => Some(plan.tasks),
                    Err(err) => return Response::err(400, format!("invalid plan: {err}")),
                },
                None => None,
            };
            let config = Store::new(&state.data_dir).load_config();
            let specs = match plan {
                Some(specs) => {
                    let _ = config;
                    specs
                }
                None => match crate::decompose::decompose_with_agent(
                    &config,
                    &goal,
                    repo.as_deref(),
                    "",
                ) {
                    Ok(specs) => specs,
                    Err(err) => return Response::err(400, err),
                },
            };
            let temp = match temp_plan_file(&state.data_dir, &specs) {
                Ok(path) => path,
                Err(err) => return Response::err(500, err),
            };
            let result = with_orchestrator(state, |orch| {
                let run = orch
                    .start(&goal, repo.as_deref(), base.as_deref(), Some(&temp), 0)
                    .map_err(http_status)?;
                Ok(json!({"run": run.meta.id, "state": run.state}))
            });
            let _ = std::fs::remove_file(&temp);
            result
        }
        _ => Response::err(404, "no such route"),
    }
}

/// An HTTP call comes from the coordinator, or from the agent whose dispatch key it carries.
fn permit(request: &Request, state: &ServerState, segments: &[&str]) -> Result<(), Response> {
    let body = json_body(request).map_err(|err| Response::err(400, err))?;
    let (from, task) = (string_field(&body, "from"), string_field(&body, "task"));
    let (run, action) = match segments {
        ["runs"] => (None, Action::Start),
        ["runs", id, "send"] => (Some(*id), Action::Send { from: &from }),
        ["runs", id, "done"] => (Some(*id), Action::Report { task: &task }),
        ["runs", id, "gate"] => (Some(*id), Action::Judge { task: &task }),
        ["runs", id, "permissions"] => (Some(*id), Action::AskPermission { task: &task }),
        ["runs", id, "permissions", _] => (Some(*id), Action::DecidePermission),
        ["runs", id, "cancel"] => (Some(*id), Action::Change),
        _ => return Ok(()),
    };
    let header = request
        .headers
        .iter()
        .find(|(name, _)| name == PROOF_HEADER)
        .map(|(_, value)| value.clone());
    let proof = header.or_else(|| body.get("proof").and_then(Value::as_str).map(str::to_owned));
    let Ok(mut orchestrator) = state.orchestrator.lock() else {
        return Err(Response::err(500, "orchestrator lock poisoned"));
    };
    let actor = orchestrator
        .allow(&Caller::api(proof), run, action)
        .map_err(|err| {
            let (status, message) = http_status(err);
            Response::err(status, message)
        })?;
    orchestrator.nest_under(match actor {
        Actor::Agent(agent) => agent,
        _ => None,
    });
    Ok(())
}

fn with_orchestrator(
    state: &ServerState,
    work: impl FnOnce(&mut Orchestrator) -> Result<Value, (u16, String)>,
) -> Response {
    let Ok(mut guard) = state.orchestrator.lock() else {
        return Response::err(500, "orchestrator lock poisoned");
    };
    match work(&mut guard) {
        Ok(body) => Response::ok(body),
        Err((status, message)) => Response::err(status, message),
    }
}

/// Write the plan to a fresh private file (`create_new`, 0600) in the orchestration data dir,
/// never in a shared temp directory.
fn temp_plan_file(
    data_dir: &Path,
    specs: &[crate::model::TaskSpec],
) -> Result<std::path::PathBuf, String> {
    use std::fs::OpenOptions;
    let dir = data_dir.join("orchestration").join("tmp");
    std::fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    let name: String = secure_token().chars().take(24).collect();
    let path = dir.join(format!("plan-{name}.json"));
    let body = serde_json::to_string(&Plan {
        tasks: specs.to_vec(),
    })
    .map_err(|err| err.to_string())?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&path).map_err(|err| err.to_string())?;
    file.write_all(body.as_bytes())
        .map_err(|err| err.to_string())?;
    Ok(path)
}

fn json_body(request: &Request) -> Result<Value, String> {
    if request.body.is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_slice::<Value>(&request.body)
        .map_err(|err| format!("invalid JSON body: {err}"))
}

fn string_field(body: &Value, key: &str) -> String {
    body.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

fn query_value<'a>(query: &'a [(String, String)], key: &str) -> Option<&'a str> {
    query
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

fn write_response(stream: &mut TcpStream, response: Response) -> Result<(), String> {
    let body = serde_json::to_string(&response.body).unwrap_or_else(|_| "{}".to_owned());
    let reason = match response.status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let head = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        response.status,
        body.len()
    );
    stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(body.as_bytes()))
        .and_then(|()| stream.flush())
        .map_err(|err| format!("write failed: {err}"))
}

/// Default config loaded from a data directory.
pub fn config_for(data_dir: &Path) -> OrchestrationConfig {
    Store::new(data_dir).load_config()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(addr: SocketAddr, path: &str, host: &str) -> String {
        let mut stream = TcpStream::connect(addr).expect("connect");
        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
        let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n");
        stream.write_all(request.as_bytes()).expect("write");
        let mut reply = String::new();
        let _ = stream.read_to_string(&mut reply);
        reply
    }

    fn temp_data_dir(name: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::TestDir::with_prefix("lumen-orch", name)
    }

    #[test]
    fn tokens_are_long_and_never_repeat() {
        let (a, b) = (secure_token(), secure_token());
        assert!(a.len() >= 64 && a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn a_slow_client_does_not_block_other_clients_and_foreign_hosts_are_refused() {
        let dir = temp_data_dir("slow");
        let handle = start_server(&dir, "127.0.0.1", 0).expect("start");
        // A client that sends half a request and then stalls.
        let mut slow = TcpStream::connect(handle.addr).expect("connect");
        slow.write_all(b"GET /health HTTP/1.1\r\nHo")
            .expect("partial");
        let started = Instant::now();
        let reply = get(handle.addr, "/health", "127.0.0.1");
        assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
        assert!(started.elapsed() < Duration::from_secs(2));
        let rebound = get(handle.addr, "/health", "evil.example");
        assert!(rebound.starts_with("HTTP/1.1 403"), "{rebound}");
        drop(slow);
        handle.shutdown();
    }
}
