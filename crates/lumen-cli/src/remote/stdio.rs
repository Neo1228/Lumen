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
//! - `read_file` (`path`): UTF-8 text capped at [`MAX_READ_BYTES`];
//! - `prompt` (`text`): a remote agent turn or the same slash commands the SSH REPL allows;
//! - `quit`: end the session.
//!
//! Responses are `{"id": N, "ok": true, ...}` or `{"id": N, "ok": false, "error": "..."}`.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use lumen_core::session::RoleKind;
use lumen_remote::RemoteChannel;
use lumen_state::{ApprovalMode, State};
use serde_json::{Value, json};

use super::{Route, route};

/// Longest file content returned by `read_file`.
const MAX_READ_BYTES: u64 = 256 * 1024;
/// Most directory entries returned by `list_dir`.
const MAX_DIR_ENTRIES: usize = 500;
/// Most workspace directories listed by `list_workspaces`.
const MAX_WORKSPACES: usize = 200;
/// Longest prompt text accepted.
const MAX_PROMPT_BYTES: usize = 32_000;
/// Wall-clock limit for one remote prompt turn.
const PROMPT_TIMEOUT_SECS: u64 = 300;
/// Poll interval while a prompt turn runs.
const PROMPT_POLL: Duration = Duration::from_millis(25);
/// Most messages returned by one `prompt` response.
const MAX_RETURNED_MESSAGES: usize = 32;
/// Longest message text returned by one `prompt` response.
const MAX_MESSAGE_BYTES: usize = 64 * 1024;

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

/// Serve the line protocol on a channel of the built-in SSH server. That server runs no shell and
/// forwards no ports, which `hello` tells the client.
pub(super) fn serve_channel(
    mut channel: RemoteChannel,
    data_dir: &Path,
    workspace: PathBuf,
) -> Result<(), String> {
    let input = std::mem::replace(&mut channel.input, std::sync::mpsc::channel().1);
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

/// Run the stdio server on `reader`/`writer` until `quit`, end of input or a write error.
pub(crate) fn serve_blocking(
    reader: impl BufRead,
    writer: impl Write,
    data_dir: &Path,
    workspace: Option<PathBuf>,
) -> Result<(), String> {
    serve(reader, writer, data_dir, workspace, true)
}

fn serve(
    reader: impl BufRead,
    mut writer: impl Write,
    data_dir: &Path,
    workspace: Option<PathBuf>,
    shell: bool,
) -> Result<(), String> {
    let workspace = workspace
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    let workspace = lumen_core::paths::canonicalize(&workspace).unwrap_or(workspace);
    let mut state = State::headless_with_data_dir(data_dir.to_path_buf());
    state.set_external_polling(false);
    state.set_session_only_writer(true);
    state.set_approval_mode(ApprovalMode::Deny);
    state.set_headless_workspace(workspace.clone());
    for line in reader.lines() {
        let line = line.map_err(|err| format!("stdin: {err}"))?;
        if line.trim().is_empty() {
            continue;
        }
        let (mut reply, quit) = handle_line(&mut state, &line);
        if !shell && reply.get("home").is_some() {
            reply["shell"] = Value::Bool(false);
        }
        let text = serde_json::to_string(&reply).map_err(|err| format!("json: {err}"))?;
        writeln!(writer, "{text}").map_err(|err| format!("stdout: {err}"))?;
        writer.flush().map_err(|err| format!("stdout: {err}"))?;
        if quit {
            break;
        }
    }
    Ok(())
}

/// Handle one request line; `true` ends the loop.
fn handle_line(state: &mut State, line: &str) -> (Value, bool) {
    let request: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(err) => {
            return (
                json!({"id": Value::Null, "ok": false, "error": format!("invalid json: {err}")}),
                false,
            );
        }
    };
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let op = request.get("op").and_then(Value::as_str).unwrap_or("");
    let (result, quit) = match op {
        "hello" => (Ok(hello(state)), false),
        "list_workspaces" => (
            list_workspaces(state, request.get("root").and_then(Value::as_str)),
            false,
        ),
        "open_workspace" => (
            open_workspace(
                state,
                request.get("path").and_then(Value::as_str).unwrap_or(""),
            ),
            false,
        ),
        "list_dir" => (
            list_dir(
                state,
                request.get("path").and_then(Value::as_str).unwrap_or(""),
            ),
            false,
        ),
        "read_file" => (
            read_file(
                state,
                request.get("path").and_then(Value::as_str).unwrap_or(""),
            ),
            false,
        ),
        "prompt" => (
            prompt(
                state,
                request.get("text").and_then(Value::as_str).unwrap_or(""),
            ),
            false,
        ),
        "quit" => (Ok(json!({})), true),
        other => (Err(format!("unknown op: {other}")), false),
    };
    let reply = match result {
        Ok(extra) => {
            let mut object = serde_json::Map::new();
            object.insert("id".to_owned(), id);
            object.insert("ok".to_owned(), Value::Bool(true));
            if let Value::Object(fields) = extra {
                for (key, value) in fields {
                    object.insert(key, value);
                }
            }
            Value::Object(object)
        }
        Err(error) => json!({"id": id, "ok": false, "error": error}),
    };
    (reply, quit)
}

fn hello(state: &State) -> Value {
    let hostname = std::env::var("HOSTNAME")
        .ok()
        .filter(|name| !name.trim().is_empty())
        .or_else(|| {
            std::fs::read_to_string("/etc/hostname")
                .ok()
                .map(|text| text.trim().to_owned())
        })
        .or_else(|| {
            std::process::Command::new("hostname")
                .output()
                .ok()
                .and_then(|out| {
                    String::from_utf8(out.stdout)
                        .ok()
                        .map(|text| text.trim().to_owned())
                })
        })
        .unwrap_or_default();
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "hostname": hostname,
        "home": home_dir().map(|path| path.display().to_string()),
        "workspace": state.cwd().display().to_string(),
    })
}

fn home_dir() -> Option<PathBuf> {
    lumen_core::proc::home_dir()
}

fn expand_path(raw: &str, base: &Path) -> PathBuf {
    if let Some(rest) = raw.strip_prefix('~')
        && (rest.is_empty() || rest.starts_with('/'))
        && let Some(home) = home_dir()
    {
        return home.join(rest.trim_start_matches('/'));
    }
    let path = Path::new(raw);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

fn list_workspaces(state: &State, root: Option<&str>) -> Result<Value, String> {
    let workspace = state.cwd().to_path_buf();
    let root_path = match root.map(str::trim).filter(|raw| !raw.is_empty()) {
        Some(raw) => expand_path(raw, &workspace),
        None => home_dir().unwrap_or_else(|| workspace.clone()),
    };
    let root_path = lumen_core::paths::canonicalize(&root_path)
        .map_err(|err| format!("{}: {err}", root_path.display()))?;
    let mut dirs: Vec<(String, PathBuf)> = Vec::new();
    let entries =
        std::fs::read_dir(&root_path).map_err(|err| format!("{}: {err}", root_path.display()))?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            dirs.push((name, path));
        }
    }
    dirs.sort_by(|a, b| a.0.cmp(&b.0));
    dirs.truncate(MAX_WORKSPACES);
    let mut workspaces: Vec<Value> = dirs
        .into_iter()
        .map(|(name, path)| {
            json!({"name": name, "path": path.display().to_string(), "active": path == workspace})
        })
        .collect();
    if !workspaces.iter().any(|item| {
        item.get("path").and_then(Value::as_str) == Some(workspace.to_string_lossy().as_ref())
    }) {
        let name = workspace
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| workspace.display().to_string());
        workspaces.insert(
            0,
            json!({"name": name, "path": workspace.display().to_string(), "active": true}),
        );
    }
    Ok(json!({"root": root_path.display().to_string(), "workspaces": workspaces}))
}

fn open_workspace(state: &mut State, raw: &str) -> Result<Value, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("path is required".into());
    }
    let base = state.cwd().to_path_buf();
    let candidate = expand_path(raw, &base);
    if !candidate.is_dir() {
        return Err(format!(
            "workspace is not a directory: {}",
            candidate.display()
        ));
    }
    let path = lumen_core::paths::canonicalize(&candidate)
        .map_err(|err| format!("{}: {err}", candidate.display()))?;
    state.set_headless_workspace(path.clone());
    Ok(json!({"workspace": path.display().to_string()}))
}

/// Resolve `raw` inside the active workspace; `..` and symlinks leaving it are refused.
fn resolve_in_workspace(state: &State, raw: &str) -> Result<PathBuf, String> {
    const ESCAPES: &str = "path escapes the workspace";
    let raw = raw.trim();
    let workspace = state.cwd().to_path_buf();
    if raw.split(['/', '\\']).any(|part| part == "..") || raw.contains('\0') {
        return Err(ESCAPES.into());
    }
    let candidate = if raw.is_empty() || raw == "." {
        workspace.clone()
    } else if Path::new(raw).is_absolute() {
        PathBuf::from(raw)
    } else {
        workspace.join(raw)
    };
    let outside = !candidate.starts_with(&workspace);
    // Merely resolving a UNC path logs in to the named server, so refuse it unseen.
    if outside && is_unc_or_device(&candidate) {
        return Err(ESCAPES.into());
    }
    let path = match lumen_core::paths::canonicalize(&candidate) {
        Ok(path) => path,
        // Outside the workspace, "not found" would tell the caller what exists there.
        Err(_) if outside => return Err(ESCAPES.into()),
        Err(err) => return Err(format!("{}: {err}", candidate.display())),
    };
    if !path.starts_with(&workspace) {
        return Err(ESCAPES.into());
    }
    Ok(path)
}

/// A Windows path that names a network share or a device; never true elsewhere.
fn is_unc_or_device(path: &Path) -> bool {
    matches!(
        path.components().next(),
        Some(Component::Prefix(prefix))
            if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
    )
}

fn list_dir(state: &State, raw: &str) -> Result<Value, String> {
    let path = resolve_in_workspace(state, raw)?;
    if !path.is_dir() {
        return Err(format!("not a directory: {}", path.display()));
    }
    let relative = path
        .strip_prefix(state.cwd())
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    let entries = std::fs::read_dir(&path).map_err(|err| format!("{}: {err}", path.display()))?;
    let mut items: Vec<(bool, String, Value)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let is_dir = meta.is_dir();
        let kind = if is_dir {
            "dir"
        } else if meta.file_type().is_symlink() {
            "link"
        } else {
            "file"
        };
        let child = entry.path();
        let rel = child
            .strip_prefix(state.cwd())
            .map(|rel| rel.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| name.clone());
        items.push((
            !is_dir,
            name.clone(),
            json!({"name": name, "path": rel, "kind": kind, "size": meta.len()}),
        ));
    }
    items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let truncated = items.len() > MAX_DIR_ENTRIES;
    let entries: Vec<Value> = items
        .into_iter()
        .take(MAX_DIR_ENTRIES)
        .map(|(_, _, item)| item)
        .collect();
    Ok(json!({"path": relative, "entries": entries, "truncated": truncated}))
}

fn read_file(state: &State, raw: &str) -> Result<Value, String> {
    let path = resolve_in_workspace(state, raw)?;
    if !path.is_file() {
        return Err(format!("not a file: {}", path.display()));
    }
    let bytes = std::fs::read(&path).map_err(|err| format!("{}: {err}", path.display()))?;
    let size = bytes.len();
    let truncated = size as u64 > MAX_READ_BYTES;
    let slice = if truncated {
        &bytes[..MAX_READ_BYTES as usize]
    } else {
        &bytes[..]
    };
    let content =
        std::str::from_utf8(slice).map_err(|_| format!("not UTF-8 text: {}", path.display()))?;
    let relative = path
        .strip_prefix(state.cwd())
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    Ok(json!({"path": relative, "size": size, "truncated": truncated, "content": content}))
}

fn prompt(state: &mut State, text: &str) -> Result<Value, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("text is required".into());
    }
    if trimmed.len() > MAX_PROMPT_BYTES {
        return Err(format!("text is longer than {MAX_PROMPT_BYTES} bytes"));
    }
    let before = message_count(state);
    match route(trimmed) {
        Route::Command => {
            state.handle_command(trimmed);
            state.tick();
        }
        Route::Refused(reason) => return Err(format!("not available remotely: {reason}")),
        Route::Prompt => {
            if state.busy() {
                return Err("remote session is busy".into());
            }
            if !state.send_prompt_text(text) {
                return Err(format!("prompt was not sent: {}", state.status()));
            }
            let deadline = Instant::now() + Duration::from_secs(PROMPT_TIMEOUT_SECS);
            loop {
                state.tick();
                if !state.busy() && state.active_agents() == 0 && !state.has_pending_io() {
                    break;
                }
                if Instant::now() >= deadline {
                    state.stop();
                    return Err(format!("prompt timed out after {PROMPT_TIMEOUT_SECS}s"));
                }
                std::thread::sleep(PROMPT_POLL);
            }
            state.tick();
        }
    }
    let messages = new_messages(state, before);
    Ok(json!({"messages": messages, "busy": state.busy(), "status": state.status().to_string()}))
}

fn message_count(state: &State) -> usize {
    state
        .active_session()
        .map(|session| session.messages.len())
        .unwrap_or(0)
}

fn new_messages(state: &State, before: usize) -> Vec<Value> {
    let Some(session) = state.active_session() else {
        return Vec::new();
    };
    let total = session.messages.len();
    let start = before.min(total);
    let start = start.max(total.saturating_sub(MAX_RETURNED_MESSAGES));
    session
        .messages
        .iter()
        .skip(start)
        .map(|msg| {
            let role = match msg.role {
                RoleKind::User => "user",
                RoleKind::Assistant => "assistant",
                RoleKind::System => "system",
            };
            let text: String = msg.text.chars().take(MAX_MESSAGE_BYTES).collect();
            json!({"role": role, "text": text, "error": msg.error})
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn run_session(workspace: &Path, data_dir: &Path, requests: &[Value]) -> Vec<Value> {
        let mut input = String::new();
        for request in requests {
            input.push_str(&request.to_string());
            input.push('\n');
        }
        let mut output = Vec::new();
        serve_blocking(
            Cursor::new(input),
            &mut output,
            data_dir,
            Some(workspace.to_path_buf()),
        )
        .expect("session");
        String::from_utf8(output)
            .expect("utf8")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("reply json"))
            .collect()
    }

    fn setup() -> (lumen_core::testutil::TestDir, PathBuf, PathBuf) {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-stdio", "ws");
        let workspace = dir.join("project");
        let data_dir = dir.join("data");
        std::fs::create_dir_all(workspace.join("src")).expect("workspace");
        std::fs::create_dir_all(workspace.join(".hidden")).expect("hidden");
        std::fs::create_dir_all(&data_dir).expect("data");
        std::fs::write(workspace.join("src/main.rs"), "fn main() {}\n").expect("file");
        std::fs::write(workspace.join("README.md"), "# readme\n").expect("readme");
        (dir, workspace, data_dir)
    }

    #[test]
    fn list_dir_reads_files_and_refuses_escapes() {
        let (_dir, workspace, data_dir) = setup();
        let outside = workspace.parent().expect("parent").to_path_buf();
        let replies = run_session(
            &workspace,
            &data_dir,
            &[
                json!({"id": 1, "op": "list_dir", "path": "."}),
                json!({"id": 2, "op": "list_dir", "path": "src"}),
                json!({"id": 3, "op": "read_file", "path": "src/main.rs"}),
                json!({"id": 4, "op": "read_file", "path": "../escape"}),
                json!({"id": 5, "op": "list_dir", "path": outside.display().to_string()}),
                json!({"id": 6, "op": "list_dir", "path": "/etc"}),
                json!({"id": 7, "op": "read_file", "path": "src"}),
                json!({"id": 8, "op": "bogus"}),
                json!({"id": 9, "op": "list_dir", "path": outside.join("absent").display().to_string()}),
            ],
        );
        assert_eq!(
            replies[8]["error"], "path escapes the workspace",
            "a missing outside path must not be told apart from an existing one"
        );
        assert_eq!(replies[0]["entries"][0]["name"], ".hidden");
        let names: Vec<&str> = replies[0]["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .filter_map(|item| item["name"].as_str())
            .collect();
        assert!(names.contains(&"src") && names.contains(&"README.md"));
        let src_dir_index = names.iter().position(|name| *name == "src").expect("src");
        let file_index = names
            .iter()
            .position(|name| *name == "README.md")
            .expect("readme");
        assert!(
            src_dir_index < file_index,
            "directories sort first: {names:?}"
        );
        assert_eq!(replies[1]["entries"][0]["name"], "main.rs");
        assert_eq!(replies[1]["entries"][0]["kind"], "file");
        assert_eq!(replies[1]["path"], "src");
        assert_eq!(replies[2]["content"], "fn main() {}\n");
        assert_eq!(replies[2]["truncated"], false);
        for index in [3, 4, 5] {
            assert_eq!(
                replies[index]["ok"], false,
                "reply {index}: {}",
                replies[index]
            );
            assert!(
                replies[index]["error"]
                    .as_str()
                    .is_some_and(|err| err.contains("escapes")),
                "{}",
                replies[index]
            );
        }
        assert_eq!(replies[6]["ok"], false, "read_file on a directory");
        assert!(
            replies[6]["error"]
                .as_str()
                .is_some_and(|err| err.contains("not a file")),
            "{}",
            replies[6]
        );
        assert_eq!(replies[7]["ok"], false);
        assert!(
            replies[7]["error"]
                .as_str()
                .is_some_and(|err| err.contains("unknown op")),
            "{}",
            replies[7]
        );
    }

    #[test]
    fn prompt_runs_allowed_commands_and_refuses_remote_shell_lines() {
        let (_dir, workspace, data_dir) = setup();
        let replies = run_session(
            &workspace,
            &data_dir,
            &[
                json!({"id": 1, "op": "prompt", "text": "/sessions"}),
                json!({"id": 2, "op": "prompt", "text": "!echo nope"}),
                json!({"id": 3, "op": "prompt", "text": "/approvals auto"}),
                json!({"id": 4, "op": "prompt", "text": "   "}),
            ],
        );
        assert_eq!(replies[0]["ok"], true, "{}", replies[0]);
        assert!(
            replies[0]["messages"]
                .as_array()
                .is_some_and(|messages| !messages.is_empty()),
            "/sessions appends a system message: {}",
            replies[0]
        );
        assert_eq!(replies[1]["ok"], false);
        assert_eq!(replies[2]["ok"], false);
        assert_eq!(replies[3]["ok"], false);
    }

    #[test]
    fn malformed_lines_get_an_error_reply_and_end_of_input_stops() {
        let (_dir, workspace, data_dir) = setup();
        let mut output = Vec::new();
        serve_blocking(
            Cursor::new(b"not json\n{\"id\":9,\"op\":\"hello\"}\n".to_vec()),
            &mut output,
            &data_dir,
            Some(workspace),
        )
        .expect("session");
        let replies: Vec<Value> = String::from_utf8(output)
            .expect("utf8")
            .lines()
            .map(|line| serde_json::from_str(line).expect("json"))
            .collect();
        assert_eq!(replies.len(), 2);
        assert_eq!(replies[0]["ok"], false);
        assert_eq!(replies[0]["id"], Value::Null);
        assert_eq!(replies[1]["ok"], true);
        assert_eq!(replies[1]["id"], 9);
    }
}
