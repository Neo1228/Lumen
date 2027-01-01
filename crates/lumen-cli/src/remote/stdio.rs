//! Line-delimited JSON transport for `lumen remote --stdio`.
//!
//! One JSON object per input line, one JSON object per output line. This is the remote half of
//! the SSH workspace connection: `ssh host -- lumen remote --stdio` runs it, and the desktop
//! talks to it over the SSH channel (with no extra port, no pairing and the user's ssh_config
//! host key verification). Ops:
//!
//! - `hello`: version, host name, home dir and the active workspace;
//! - `list_workspaces` (`root` optional): directories under `root` (default home) plus the
//!   active workspace;
//! - `open_workspace` (`path`): switch the headless session's workspace to a directory;
//! - `list_dir` (`path` relative to the workspace): entries for the remote file tree;
//! - `read_file` (`path`): UTF-8 text capped at [`files::MAX_READ_BYTES`], with its SHA-256;
//! - `write_file` (`path`, `content`, `expected` SHA-256 optional): replace a file, refusing
//!   when it changed since it was read;
//! - `git_status`, `git_diff` (`path` optional): the workspace's repository state and diff;
//! - `search_files` (`query`), `search_text` (`query`; `regex`, `case_sensitive`, `whole_word`,
//!   `include`, `exclude` optional): find files by name or lines by content;
//! - `git_stage`, `git_unstage` (`paths` or `all`), `git_commit` (`message`), `git_branches`,
//!   `git_switch` (`branch`, `create` optional): source control;
//! - `worktrees`, `worktree_create` (`branch`, `base` optional): the repository's checkouts;
//! - `models`: the models this host can run a turn with;
//! - `ports`: TCP ports listening on this host;
//! - `prompt` (`text`; `stream`, `approvals`, `session`, `model`, `effort` optional): an agent
//!   turn or one of the slash commands the SSH REPL allows;
//! - `approve` (`approval`; `answers` to an agent's questions, `without_viewing` to allow files
//!   that cannot be shown) / `deny` and `stop`: answer or end the running turn;
//! - `turns`, `attach` (`turn`, `from`): find and follow a turn started on another connection;
//! - `quit`: end the session.
//!
//! Responses are `{"id": N, "ok": true, ...}` or `{"id": N, "ok": false, "error": "..."}`. A
//! streamed turn also writes `{"id": N, "event": "..."}` lines before its response. A turn keeps
//! running when the client disconnects: its events go to a log in the data directory, so a later
//! connection can follow it with `attach` and answer its approvals.

mod files;
mod repo;
mod turns;

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use lumen_remote::RemoteChannel;
use lumen_state::{Permission, State};
use serde_json::{Value, json};

use super::{Route, permission, route};

/// Longest prompt text accepted.
const MAX_PROMPT_BYTES: usize = 32_000;
/// Longest input line accepted (a file write carries the whole file).
const MAX_INPUT_LINE: usize = 8 * 1024 * 1024;
/// How often a running or followed turn is advanced.
const TURN_POLL: Duration = Duration::from_millis(25);

/// SSH channel input as a byte stream; ends when the client closes its side.
struct ChannelReader {
    input: Receiver<Vec<u8>>,
    chunk: std::io::Cursor<Vec<u8>>,
}

impl Read for ChannelReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            let read = self.chunk.read(buf)?;
            if read > 0 || buf.is_empty() {
                return Ok(read);
            }
            let Ok(next) = self.input.recv() else {
                return Ok(0);
            };
            self.chunk = std::io::Cursor::new(next);
        }
    }
}

/// SSH channel output as a byte sink; blocks while the client is slow.
struct ChannelWriter(RemoteChannel);

impl Write for ChannelWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .output
            .blocking_send(buf.to_vec())
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::BrokenPipe))?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Serve the line protocol on a channel of the built-in SSH server. That server runs no shell
/// and forwards no ports, which `hello` tells the client.
pub(super) fn serve_channel(
    mut channel: RemoteChannel,
    data_dir: &Path,
    workspace: PathBuf,
) -> Result<(), String> {
    let input = std::mem::replace(&mut channel.input, mpsc::channel().1);
    let reader = BufReader::new(ChannelReader {
        input,
        chunk: std::io::Cursor::default(),
    });
    serve(
        reader,
        ChannelWriter(channel),
        data_dir,
        Some(workspace),
        false,
    )
}

/// Run the stdio server on `reader`/`writer` until `quit`, or end of input once no turn runs.
pub(crate) fn serve_blocking(
    reader: impl BufRead + Send + 'static,
    writer: impl Write,
    data_dir: &Path,
    workspace: Option<PathBuf>,
) -> Result<(), String> {
    serve(reader, writer, data_dir, workspace, true)
}

fn serve(
    reader: impl BufRead + Send + 'static,
    writer: impl Write,
    data_dir: &Path,
    workspace: Option<PathBuf>,
    shell: bool,
) -> Result<(), String> {
    let workspace = workspace
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    let workspace = lumen_core::paths::canonicalize(&workspace).unwrap_or(workspace);
    let mut state =
        State::headless_with_data_dir(data_dir.to_path_buf(), lumen_state::HeadlessRun::STORED);
    state.set_external_polling(false);
    state.set_session_only_writer(true);
    state.set_headless_workspace(workspace);
    // A value would have to cross the link and the turn's control file.
    state.refuse_secrets(
        "a secret cannot be typed for a chat on a remote host; it has to be set on that machine",
    );
    run(state, reader, writer, data_dir, shell)
}

/// The protocol loop over an already prepared headless state.
fn run(
    state: State,
    reader: impl BufRead + Send + 'static,
    writer: impl Write,
    data_dir: &Path,
    shell: bool,
) -> Result<(), String> {
    let mut state = state;
    let stored = state.permission();
    // Nothing asks anyone before a client has said that it can answer.
    state.set_run_permission(permission::of_turn(stored, None, false), true);
    let mut server = Server {
        state,
        stored,
        chosen: stored,
        data_dir: data_dir.to_path_buf(),
        turn_dir: turns::turn_dir(data_dir),
        turn: None,
        follow: None,
        out: Output {
            writer: Box::new(writer),
            gone: false,
        },
        shell,
    };
    turns::sweep_old(&server.turn_dir);
    let lines = spawn_reader(reader)?;
    let mut input_open = true;
    loop {
        let active = server.turn.is_some() || server.follow.is_some();
        let line = if !input_open {
            if !active || (server.turn.is_none() && server.out.gone) {
                break;
            }
            std::thread::sleep(TURN_POLL);
            None
        } else if active {
            match lines.recv_timeout(TURN_POLL) {
                Ok(line) => Some(line),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => {
                    input_open = false;
                    None
                }
            }
        } else {
            match lines.recv() {
                Ok(line) => Some(line),
                Err(_) => break,
            }
        };
        if let Some(line) = line {
            let line = line.map_err(|err| format!("stdin: {err}"))?;
            if !line.trim().is_empty() && server.handle_line(&line) {
                break;
            }
        }
        server.pump();
    }
    Ok(())
}

fn spawn_reader(
    reader: impl BufRead + Send + 'static,
) -> Result<Receiver<std::io::Result<String>>, String> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("lumen-remote-input".to_owned())
        .spawn(move || {
            let mut reader = reader;
            loop {
                let mut bytes = Vec::new();
                let read = (&mut reader)
                    .take(MAX_INPUT_LINE as u64)
                    .read_until(b'\n', &mut bytes);
                let line = match read {
                    Ok(0) => break,
                    Ok(_) => Ok(String::from_utf8_lossy(&bytes).trim_end().to_owned()),
                    Err(err) => Err(err),
                };
                let failed = line.is_err();
                if tx.send(line).is_err() || failed {
                    break;
                }
            }
        })
        .map_err(|err| format!("could not start the input reader: {err}"))?;
    Ok(rx)
}

/// The client side of the connection. Once a write fails the client is gone, and output is
/// dropped: a running turn still completes and is logged.
struct Output<'a> {
    writer: Box<dyn Write + 'a>,
    gone: bool,
}

impl Output<'_> {
    fn send(&mut self, value: &Value) {
        if self.gone {
            return;
        }
        let sent = serde_json::to_string(value)
            .map_err(std::io::Error::other)
            .and_then(|text| writeln!(self.writer, "{text}"))
            .and_then(|()| self.writer.flush());
        self.gone = sent.is_err();
    }
}

struct Server<'a> {
    state: State,
    /// What this machine's own settings say, before any client named a mode.
    stored: Permission,
    /// The stored value, or the stricter one this session chose.
    chosen: Permission,
    data_dir: PathBuf,
    turn_dir: PathBuf,
    turn: Option<turns::Turn>,
    follow: Option<turns::Follow>,
    out: Output<'a>,
    shell: bool,
}

/// What one request produced: a response now, or nothing until a turn ends.
enum Handled {
    Reply(Result<Value, String>),
    Deferred,
}

fn reply_line(id: &Value, result: Result<Value, String>) -> Value {
    match result {
        Ok(extra) => {
            let mut object = serde_json::Map::new();
            object.insert("id".to_owned(), id.clone());
            object.insert("ok".to_owned(), Value::Bool(true));
            if let Value::Object(fields) = extra {
                object.extend(fields);
            }
            Value::Object(object)
        }
        Err(error) => json!({"id": id, "ok": false, "error": error}),
    }
}

impl Server<'_> {
    /// Handle one request line; `true` ends the loop.
    fn handle_line(&mut self, line: &str) -> bool {
        let request: Value = match serde_json::from_str(line) {
            Ok(value) => value,
            Err(err) => {
                let reply = reply_line(&Value::Null, Err(format!("invalid json: {err}")));
                self.out.send(&reply);
                return false;
            }
        };
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let op = request.get("op").and_then(Value::as_str).unwrap_or("");
        let text = |key: &str| request.get(key).and_then(Value::as_str).unwrap_or("");
        let quit = op == "quit";
        let handled = match op {
            "hello" => Handled::Reply(Ok(self.hello())),
            "list_workspaces" => Handled::Reply(files::list_workspaces(
                &self.state,
                request.get("root").and_then(Value::as_str),
            )),
            "open_workspace" => Handled::Reply(if self.turn.is_some() {
                Err("a turn is running in this session".to_owned())
            } else {
                files::open_workspace(&mut self.state, text("path"))
            }),
            "list_dir" => Handled::Reply(files::list_dir(&self.state, text("path"))),
            "read_file" => Handled::Reply(files::read_file(&self.state, text("path"))),
            "write_file" => Handled::Reply(files::write_file(
                &self.state,
                text("path"),
                request.get("content").and_then(Value::as_str),
                request.get("expected").and_then(Value::as_str),
            )),
            "git_status" => Handled::Reply(files::git_status(&self.state)),
            "git_diff" => Handled::Reply(files::git_diff(&self.state, text("path"))),
            "search_files" => Handled::Reply(repo::search_files(&self.state, text("query"))),
            "search_text" => Handled::Reply(repo::search_text(&self.state, &request)),
            "git_stage" => Handled::Reply(repo::stage(&self.state, &request, false)),
            "git_unstage" => Handled::Reply(repo::stage(&self.state, &request, true)),
            "git_commit" => Handled::Reply(repo::commit(&self.state, text("message"))),
            "git_branches" => Handled::Reply(repo::branches(&self.state)),
            // Changing what is checked out under a running agent would corrupt its work.
            "git_switch" => Handled::Reply(if self.turn.is_some() {
                Err("a turn is running in this session".to_owned())
            } else {
                repo::switch(
                    &self.state,
                    text("branch"),
                    request.get("create").and_then(Value::as_bool) == Some(true),
                )
            }),
            "worktrees" => Handled::Reply(repo::worktrees(&self.state)),
            "worktree_create" => {
                Handled::Reply(repo::create_worktree(&self.state, &self.data_dir, &request))
            }
            "models" => Handled::Reply(Ok(self.models())),
            "ports" => Handled::Reply(Ok(files::ports(&self.state))),
            "prompt" => self.prompt(&id, &request),
            "approve" | "deny" => Handled::Reply(self.control(&request, false)),
            "restore" => Handled::Reply(if self.turn.is_some() {
                Err("a turn is running in this session".to_owned())
            } else {
                turns::restore(&mut self.state, &request)
            }),
            "stop" => Handled::Reply(self.control(&request, true)),
            "turns" => Handled::Reply(Ok(turns::list(&self.turn_dir))),
            "attach" => self.attach(
                &id,
                text("turn"),
                request.get("from").and_then(Value::as_u64).unwrap_or(0),
            ),
            "quit" => {
                // A deliberate end of the session also ends its turn.
                if let Some(mut turn) = self.turn.take() {
                    // The provider is cancelled; do not wait for it to acknowledge.
                    self.state.stop();
                    let (turn_id, result) = turn.finish(&mut self.state, &mut self.out);
                    let reply = reply_line(&turn_id, result);
                    self.out.send(&reply);
                }
                Handled::Reply(Ok(json!({})))
            }
            other => Handled::Reply(Err(format!("unknown op: {other}"))),
        };
        if let Handled::Reply(result) = handled {
            let reply = reply_line(&id, result);
            self.out.send(&reply);
        }
        quit
    }

    fn hello(&self) -> Value {
        let hostname = lumen_common::proc::login_env::var("HOSTNAME")
            .ok()
            .filter(|name| !name.trim().is_empty())
            .or_else(|| {
                std::fs::read_to_string("/etc/hostname")
                    .ok()
                    .map(|text| text.trim().to_owned())
            })
            .or_else(|| {
                lumen_common::proc::command("hostname")
                    .output()
                    .ok()
                    .and_then(|out| String::from_utf8(out.stdout).ok())
                    .map(|text| text.trim().to_owned())
            })
            .unwrap_or_default();
        let mut hello = json!({
            "version": env!("CARGO_PKG_VERSION"),
            "protocol": 3,
            "hostname": hostname,
            "home": files::home_dir().map(|path| path.display().to_string()),
            "workspace": self.state.cwd().display().to_string(),
        });
        if !self.shell
            && let Some(object) = hello.as_object_mut()
        {
            object.insert("shell".to_owned(), Value::Bool(false));
        }
        hello
    }

    fn models(&self) -> Value {
        let settings = self.state.settings();
        json!({
            "models": self.state.filtered_models(),
            "current": {"provider": settings.provider, "id": settings.model},
        })
    }

    /// Apply the model and effort a prompt asks for.
    fn choose_model(&mut self, request: &Value) -> Result<(), String> {
        if let Some(model) = request.get("model").filter(|model| !model.is_null()) {
            let text = |key: &str| model.get(key).and_then(Value::as_str).unwrap_or("");
            let (provider, id) = (text("provider"), text("id"));
            self.state.select_model(provider, id);
            let settings = self.state.settings();
            if settings.provider != provider || settings.model != id {
                return Err(format!(
                    "this host has no model {id} from {provider}; choose another model"
                ));
            }
        }
        if let Some(effort) = request
            .get("effort")
            .and_then(|effort| serde_json::from_value(effort.clone()).ok())
        {
            self.state.select_effort(effort);
        }
        Ok(())
    }

    fn prompt(&mut self, id: &Value, request: &Value) -> Handled {
        let text = request.get("text").and_then(Value::as_str).unwrap_or("");
        let trimmed = text.trim();
        let refuse = |error: String| Handled::Reply(Err(error));
        if trimmed.is_empty() {
            return refuse("text is required".to_owned());
        }
        if trimmed.len() > MAX_PROMPT_BYTES {
            return refuse(format!("text is longer than {MAX_PROMPT_BYTES} bytes"));
        }
        let flag = |key: &str| request.get(key).and_then(Value::as_bool) == Some(true);
        match route(trimmed, self.stored, self.chosen) {
            Route::Refused(reason) => {
                return refuse(format!("not available remotely: {reason}"));
            }
            Route::Command => {
                if self.turn.is_some() {
                    return refuse("remote session is busy".to_owned());
                }
                let before = turns::message_count(&self.state);
                let choice = permission::chooses(trimmed);
                // A choice starts from what is in force. Anything else may start an agent, whose
                // cards nobody would see.
                self.state.set_run_permission(
                    if choice {
                        self.chosen
                    } else {
                        permission::of_turn(self.chosen, None, false)
                    },
                    true,
                );
                self.state.handle_command(trimmed);
                if choice {
                    self.chosen = self.state.permission().within(self.stored);
                }
                self.state.tick();
                return Handled::Reply(Ok(json!({
                    "messages": turns::messages_since(&self.state, before),
                    "busy": self.state.busy(),
                    "status": self.state.status().to_string(),
                })));
            }
            Route::Prompt => {}
        }
        if self.turn.is_some() || self.follow.is_some() || self.state.busy() {
            return refuse("remote session is busy".to_owned());
        }
        if let Some(wanted) = request.get("session").and_then(Value::as_str) {
            if let Some(index) = self
                .state
                .sessions()
                .iter()
                .position(|session| session.id == wanted)
            {
                self.state.select_session(index);
            } else {
                self.state.new_session();
            }
        } else if flag("new_session") {
            self.state.new_session();
        }
        if let Err(err) = self.choose_model(request) {
            return refuse(err);
        }
        let permission = self.turn_permission(request.get("mode"), flag("approvals"));
        self.state
            .set_run_permission(permission, !flag("approvals"));
        if !self.state.send_prompt_text(text) {
            return refuse(format!("prompt was not sent: {}", self.state.status()));
        }
        self.turn = Some(turns::Turn::start(
            &self.turn_dir,
            &self.state,
            id.clone(),
            flag("stream"),
            &mut self.out,
        ));
        Handled::Deferred
    }

    /// The permission of a turn whose client names `mode`. A mode the policy of this machine
    /// forbids counts as none.
    fn turn_permission(&self, mode: Option<&Value>, answers: bool) -> Permission {
        let named = permission::of_turn(self.chosen, mode.and_then(Value::as_str), answers);
        if self.state.permission_lock(named).is_none() {
            named
        } else {
            permission::of_turn(self.chosen, None, answers)
        }
    }

    /// `approve`, `deny` or `stop` the turn this process runs, or the one it follows.
    fn control(&mut self, request: &Value, stop: bool) -> Result<Value, String> {
        if self.turn.is_some() {
            if stop {
                self.state.stop();
            } else {
                turns::decide(&mut self.state, request)?;
            }
            return Ok(json!({}));
        }
        match &self.follow {
            Some(follow) => follow.control(request).map(|()| json!({})),
            None => Err("no turn is running".to_owned()),
        }
    }

    fn attach(&mut self, id: &Value, turn: &str, from: u64) -> Handled {
        if self.turn.is_some() || self.follow.is_some() {
            return Handled::Reply(Err("remote session is busy".to_owned()));
        }
        match turns::Follow::open(&self.turn_dir, turn, from, id.clone()) {
            Ok(follow) => {
                self.follow = Some(follow);
                Handled::Deferred
            }
            Err(err) => Handled::Reply(Err(err)),
        }
    }

    /// Advance the running or followed turn and send what it produced.
    fn pump(&mut self) {
        if let Some(turn) = self.turn.as_mut()
            && let Some((id, result)) = turn.pump(&mut self.state, &mut self.out)
        {
            self.turn = None;
            let reply = reply_line(&id, result);
            self.out.send(&reply);
        }
        if let Some(follow) = self.follow.as_mut()
            && let Some(result) = follow.pump(&mut self.out)
        {
            let reply = reply_line(&follow.id, result);
            self.follow = None;
            self.out.send(&reply);
        }
    }
}

#[cfg(test)]
mod tests;
