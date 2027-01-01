//! Client-side services an ACP agent may call: `fs/*` and `terminal/*`.
//!
//! Every path is confined to the session working directory and symlink escapes are refused.
//! Terminals run `command` + `args` directly (never through a shell string) with bounded output.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use lumen_common::sandbox::Level;
use lumen_common::text_encoding;
use serde_json::{Value, json};

use crate::native::command_sandbox;

/// Longest file `fs/read_text_file` returns.
const MAX_READ_BYTES: u64 = 4 * 1024 * 1024;
/// Longest file `fs/write_text_file` accepts.
const MAX_WRITE_BYTES: usize = 8 * 1024 * 1024;
/// Default output kept per terminal when the agent sets no limit.
const DEFAULT_OUTPUT_LIMIT: usize = 1024 * 1024;
/// Terminals one session may hold open.
const MAX_TERMINALS: usize = 16;

/// Resolve `path` (absolute) inside `root`, refusing `..` escapes and symlinks that leave it.
/// The deepest existing ancestor is canonicalised, so a not-yet-created file is still checked.
pub(crate) fn resolve_in_root(root: &Path, path: &str) -> Result<PathBuf, String> {
    let candidate = PathBuf::from(path);
    if !candidate.is_absolute() {
        return Err(format!("path must be absolute: {path}"));
    }
    let mut normal = PathBuf::new();
    for component in candidate.components() {
        match component {
            Component::ParentDir => {
                if !normal.pop() {
                    return Err("path escapes the filesystem root".to_string());
                }
            }
            Component::CurDir => {}
            other => normal.push(other.as_os_str()),
        }
    }
    let canonical_root = lumen_common::paths::canonicalize(root)
        .map_err(|err| format!("workspace root unavailable: {err}"))?;
    let mut probe = normal.clone();
    let mut tail: Vec<OsString> = Vec::new();
    let resolved = loop {
        match lumen_common::paths::canonicalize(&probe) {
            Ok(real) => break real,
            Err(_) => {
                // A link that does not resolve would be followed by the write, wherever it
                // points.
                if std::fs::symlink_metadata(&probe).is_ok_and(|meta| meta.is_symlink()) {
                    return Err(format!("path goes through a broken link: {path}"));
                }
                let Some(name) = probe.file_name().map(ToOwned::to_owned) else {
                    return Err(format!("path does not resolve: {path}"));
                };
                tail.push(name);
                if !probe.pop() {
                    return Err(format!("path does not resolve: {path}"));
                }
            }
        }
    };
    let mut full = resolved;
    for name in tail.into_iter().rev() {
        full.push(name);
    }
    if !full.starts_with(&canonical_root) {
        return Err(format!("path is outside the workspace: {path}"));
    }
    Ok(full)
}

/// The session folder `path` belongs to: the first of `primary` and `extra` that holds it, else
/// `primary`, whose check then refuses it.
pub(crate) fn root_for<'a>(primary: &'a Path, extra: &'a [PathBuf], path: &str) -> &'a Path {
    std::iter::once(primary)
        .chain(extra.iter().map(PathBuf::as_path))
        .find(|root| resolve_in_root(root, path).is_ok())
        .unwrap_or(primary)
}

/// Path components that must never be written by an agent through the client.
pub(crate) fn is_protected_write(root: &Path, full: &Path) -> bool {
    let relative = lumen_common::paths::canonicalize(root)
        .ok()
        .and_then(|root| full.strip_prefix(root).ok().map(Path::to_path_buf))
        .unwrap_or_else(|| full.to_path_buf());
    relative
        .components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case(".git"))
}

/// Read `path` as text with optional 1-based `line` and `limit` (lines).
pub(crate) fn read_text(
    full: &Path,
    line: Option<u64>,
    limit: Option<u64>,
) -> Result<String, String> {
    let meta = std::fs::metadata(full).map_err(|err| format!("cannot read file: {err}"))?;
    if !meta.is_file() {
        return Err("not a regular file".to_string());
    }
    if meta.len() > MAX_READ_BYTES {
        return Err(format!("file is larger than {MAX_READ_BYTES} bytes"));
    }
    let bytes = std::fs::read(full).map_err(|err| format!("cannot read file: {err}"))?;
    // Marked files are decoded; anything that does not decode is shown as it was before.
    let text = text_encoding::decode(&bytes).map_or_else(
        |_| String::from_utf8_lossy(&bytes).into_owned(),
        |(text, _)| text,
    );
    if line.is_none() && limit.is_none() {
        return Ok(text);
    }
    let skip = usize::try_from(line.unwrap_or(1).saturating_sub(1)).unwrap_or(usize::MAX);
    let take = limit.map_or(usize::MAX, |n| usize::try_from(n).unwrap_or(usize::MAX));
    Ok(text.split_inclusive('\n').skip(skip).take(take).collect())
}

/// Write `content` to `full`, creating parents under the (already validated) path. A file that
/// starts with a byte order mark keeps its encoding. Returns the bytes written.
pub(crate) fn write_text(full: &Path, content: &str) -> Result<Vec<u8>, String> {
    if content.len() > MAX_WRITE_BYTES {
        return Err(format!("content is larger than {MAX_WRITE_BYTES} bytes"));
    }
    if let Some(parent) = full.parent() {
        std::fs::create_dir_all(parent).map_err(|err| format!("cannot create directory: {err}"))?;
    }
    // `full` was resolved, so a link here appeared after the check.
    if std::fs::symlink_metadata(full).is_ok_and(|meta| meta.is_symlink()) {
        return Err("cannot write through a link".to_string());
    }
    let bytes = text_encoding::encode_over(content, text_encoding::file_encoding(full));
    // Temp file, fsync and rename: a full disk or a crash leaves the old file whole.
    crate::native::gate::write_whole(full, &bytes)
        .map_err(|err| format!("cannot write file: {err}"))?;
    Ok(bytes)
}

/// Exit state of a terminal command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExitInfo {
    pub code: Option<i32>,
    pub signal: Option<String>,
}

struct Terminal {
    child: Child,
    buf: Arc<Mutex<Vec<u8>>>,
    truncated: Arc<AtomicBool>,
    exit: Option<ExitInfo>,
    /// Until the child is reaped, its turn can end it.
    listed: Option<lumen_common::proc::turn_env::Listed>,
    /// What the sandbox of the command relies on.
    _hold: lumen_common::sandbox::Hold,
}

impl Terminal {
    fn poll(&mut self) -> Option<ExitInfo> {
        if self.exit.is_none()
            && let Ok(Some(status)) = self.child.try_wait()
        {
            self.exit = Some(exit_info(status));
            // Its number may be another process's from here on. Elsewhere the listing is a
            // job, which stays until the terminal goes, as what the command left running does.
            if cfg!(unix) {
                drop(self.listed.take());
            }
        }
        self.exit.clone()
    }
}

fn exit_info(status: std::process::ExitStatus) -> ExitInfo {
    #[cfg(unix)]
    let signal = {
        use std::os::unix::process::ExitStatusExt;
        status.signal().map(|sig| format!("SIG{sig}"))
    };
    #[cfg(not(unix))]
    let signal = None;
    ExitInfo {
        code: status.code(),
        signal,
    }
}

fn pump_output(
    mut reader: impl Read + Send + 'static,
    buf: Arc<Mutex<Vec<u8>>>,
    truncated: Arc<AtomicBool>,
    limit: usize,
) {
    std::thread::spawn(move || {
        let mut chunk = [0u8; 8192];
        loop {
            let read = match reader.read(&mut chunk) {
                Ok(0) | Err(_) => return,
                Ok(read) => read,
            };
            let Ok(mut out) = buf.lock() else { return };
            out.extend_from_slice(&chunk[..read]);
            if out.len() > limit {
                let cut = out.len() - limit;
                out.drain(..cut);
                truncated.store(true, Ordering::Relaxed);
            }
        }
    });
}

/// The variables the agent asks for.
fn requested_env(params: &Value) -> Vec<(String, String)> {
    let pairs = params.get("env").and_then(Value::as_array);
    pairs
        .into_iter()
        .flatten()
        .filter_map(|pair| {
            let name = pair.get("name")?.as_str()?;
            let value = pair.get("value")?.as_str()?;
            (!name.is_empty() && !name.contains('=')).then(|| (name.to_owned(), value.to_owned()))
        })
        .collect()
}

/// `program args` with `env` set inside the sandbox: a variable such as `LD_PRELOAD` on the
/// sandbox helper itself would run the agent's code outside. Lumen's own are not for the agent
/// to set.
fn with_env_inside(
    program: OsString,
    args: Vec<OsString>,
    env: &[(String, String)],
) -> (OsString, Vec<OsString>) {
    if env.is_empty() || cfg!(windows) {
        return (program, args);
    }
    let set = env
        .iter()
        .filter(|(name, _)| !name.to_ascii_uppercase().starts_with("LUMEN_"))
        .map(|(name, value)| OsString::from(format!("{name}={value}")));
    // `--` ends the options: a name may begin with a dash.
    let all = std::iter::once("--".into())
        .chain(set)
        .chain([program])
        .chain(args)
        .collect();
    ("/usr/bin/env".into(), all)
}

/// The terminals one ACP session created.
#[derive(Default)]
pub(crate) struct Terminals {
    next: u64,
    open: HashMap<String, Terminal>,
}

impl std::fmt::Debug for Terminals {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Terminals")
            .field("open", &self.open.len())
            .finish()
    }
}

impl Terminals {
    /// Start a command; returns its terminal id.
    pub(crate) fn create(&mut self, root: &Path, params: &Value) -> Result<String, String> {
        if self.open.len() >= MAX_TERMINALS {
            return Err("too many open terminals".to_string());
        }
        let command = params
            .get("command")
            .and_then(Value::as_str)
            .filter(|c| !c.is_empty())
            .ok_or("missing command")?;
        let program = lumen_common::host::program(lumen_common::proc::resolve_program(command));
        let args: Vec<OsString> = params
            .get("args")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .map(OsString::from)
                    .collect()
            })
            .unwrap_or_default();
        let cwd = match params.get("cwd").and_then(Value::as_str) {
            Some(cwd) => resolve_in_root(root, cwd)?,
            None => root.to_path_buf(),
        };
        let env = requested_env(params);
        let level = command_sandbox::level();
        let mut hold = lumen_common::sandbox::Hold::default();
        // An ACP terminal has no way to ask for the network, so it stays closed when offline.
        let mut cmd = if level == Level::Off {
            let mut cmd = lumen_common::proc::agent_command(program);
            cmd.args(args).envs(env);
            cmd
        } else {
            let place = command_sandbox::Place {
                root,
                cwd: &cwd,
                shared: &[],
                secrets: None,
            };
            let (program, args) = with_env_inside(program.into_os_string(), args, &env);
            let confined = command_sandbox::confined(
                place,
                &program,
                &args,
                level,
                command_sandbox::Network::Closed,
            )?;
            hold = confined.hold;
            let mut cmd = confined.command;
            if cfg!(windows) {
                // Passed on by the helper, which gets none of them.
                cmd.envs(env);
            }
            cmd.env("TMPDIR", confined.tmpdir);
            cmd
        };
        // A command the agent asked for is part of the agent.
        lumen_common::proc::withhold_lumen_secrets(&mut cmd);
        // Last, so that the agent's request cannot say it is someone else.
        lumen_common::proc::turn_env::apply(&mut cmd);
        cmd.current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let limit = params
            .get("outputByteLimit")
            .and_then(Value::as_u64)
            .map_or(DEFAULT_OUTPUT_LIMIT, |n| {
                usize::try_from(n)
                    .unwrap_or(DEFAULT_OUTPUT_LIMIT)
                    .clamp(1, 16 * DEFAULT_OUTPUT_LIMIT)
            });
        hold.complete(&mut cmd);
        let (mut child, listed) = lumen_common::proc::turn_env::spawn(&mut cmd)
            .map_err(|err| format!("cannot start {command}: {err}"))?;
        let buf = Arc::new(Mutex::new(Vec::new()));
        let truncated = Arc::new(AtomicBool::new(false));
        if let Some(stdout) = child.stdout.take() {
            pump_output(stdout, Arc::clone(&buf), Arc::clone(&truncated), limit);
        }
        if let Some(stderr) = child.stderr.take() {
            pump_output(stderr, Arc::clone(&buf), Arc::clone(&truncated), limit);
        }
        self.next += 1;
        let id = format!("term_{}", self.next);
        self.open.insert(
            id.clone(),
            Terminal {
                child,
                buf,
                truncated,
                exit: None,
                listed: Some(listed),
                _hold: hold,
            },
        );
        Ok(id)
    }

    /// `terminal/output` result.
    pub(crate) fn output(&mut self, id: &str) -> Result<Value, String> {
        let term = self.open.get_mut(id).ok_or("unknown terminal")?;
        let exit = term.poll();
        let bytes = term.buf.lock().map(|b| b.clone()).unwrap_or_default();
        let text = String::from_utf8_lossy(&bytes)
            .trim_start_matches('\u{FFFD}')
            .to_string();
        let mut out = json!({
            "output": text,
            "truncated": term.truncated.load(Ordering::Relaxed),
        });
        if let Some(exit) = exit
            && let Some(object) = out.as_object_mut()
        {
            object.insert(
                "exitStatus".to_string(),
                json!({"exitCode": exit.code, "signal": exit.signal}),
            );
        }
        Ok(out)
    }

    /// Current exit state, `None` while running.
    pub(crate) fn exit_of(&mut self, id: &str) -> Result<Option<ExitInfo>, String> {
        let term = self.open.get_mut(id).ok_or("unknown terminal")?;
        Ok(term.poll())
    }

    /// `terminal/kill`: stop the command, keep the terminal readable.
    pub(crate) fn kill(&mut self, id: &str) -> Result<(), String> {
        let term = self.open.get_mut(id).ok_or("unknown terminal")?;
        if term.poll().is_none() {
            crate::process::kill_child_tree(&mut term.child);
            let _ = term.child.wait();
            term.poll();
        }
        Ok(())
    }

    /// `terminal/release`: kill if running and forget the terminal.
    pub(crate) fn release(&mut self, id: &str) -> Result<(), String> {
        let mut term = self.open.remove(id).ok_or("unknown terminal")?;
        if term.poll().is_none() {
            crate::process::kill_child_tree(&mut term.child);
            let _ = term.child.wait();
        }
        Ok(())
    }

    /// Kill everything still running (turn end, cancel, crash).
    pub(crate) fn kill_all(&mut self) {
        for (_, mut term) in self.open.drain() {
            if term.poll().is_none() {
                crate::process::kill_child_tree(&mut term.child);
                let _ = term.child.wait();
            }
        }
    }
}

impl Drop for Terminals {
    fn drop(&mut self) {
        self.kill_all();
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn an_acp_write_replaces_the_file_atomically() {
        use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-acp", "write");
        let file = dir.join("a.sh");
        std::fs::write(&file, "old").expect("write");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).expect("mode");
        let before = std::fs::metadata(&file).expect("meta").ino();
        write_text(&file, "new").expect("write");
        let after = std::fs::metadata(&file).expect("meta");
        assert_ne!(after.ino(), before);
        assert_eq!(after.permissions().mode() & 0o777, 0o755);
        assert_eq!(std::fs::read_dir(&*dir).expect("list").count(), 1);
    }

    use super::*;

    fn temp_root(name: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::TestDir::with_prefix("lumen-acp-host", name)
    }

    #[test]
    fn resolves_inside_and_refuses_escapes() {
        let root = temp_root("resolve");
        let inside = root.join("src/new.rs");
        let ok = resolve_in_root(&root, inside.to_str().unwrap()).unwrap();
        assert!(ok.ends_with("src/new.rs"));
        let escape = format!("{}/../outside.txt", root.display());
        assert!(resolve_in_root(&root, &escape).is_err());
        assert!(resolve_in_root(&root, "relative/path").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlink_escape() {
        let root = temp_root("symlink");
        let outside = temp_root("symlink-out");
        std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
        let target = root.join("link/secret.txt");
        assert!(resolve_in_root(&root, target.to_str().unwrap()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_dangling_link_that_would_be_written_through() {
        let root = temp_root("dangling");
        let outside = temp_root("dangling-out");
        std::os::unix::fs::symlink(outside.join("not-yet"), root.join("notes.txt")).unwrap();
        let target = root.join("notes.txt");
        assert!(resolve_in_root(&root, target.to_str().unwrap()).is_err());
        assert!(write_text(&target, "x").is_err());
        assert!(!outside.join("not-yet").exists());
    }

    #[test]
    fn read_window_and_write_round_trip() {
        let root = temp_root("rw");
        let file = root.join("a.txt");
        write_text(&file, "one\ntwo\nthree\nfour\n").unwrap();
        assert_eq!(read_text(&file, Some(2), Some(2)).unwrap(), "two\nthree\n");
        assert_eq!(
            read_text(&file, None, None).unwrap(),
            "one\ntwo\nthree\nfour\n"
        );
        assert!(is_protected_write(
            &root,
            &root.join(".git/hooks/pre-commit")
        ));
        assert!(!is_protected_write(&root, &file));
    }

    #[cfg(unix)]
    #[test]
    fn terminal_runs_without_a_shell_and_reports_exit() {
        let root = temp_root("term");
        let mut terminals = Terminals::default();
        let id = terminals
            .create(
                &root,
                &json!({"command": "echo", "args": ["hello; rm -rf /"]}),
            )
            .unwrap();
        for _ in 0..100 {
            if terminals.exit_of(&id).unwrap().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        let out = terminals.output(&id).unwrap();
        assert_eq!(out["output"], "hello; rm -rf /\n");
        assert_eq!(out["exitStatus"]["exitCode"], 0);
        terminals.release(&id).unwrap();
        assert!(terminals.output(&id).is_err());
    }

    /// A variable on the sandbox helper would act outside the sandbox.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn a_confined_terminal_gets_its_variables_and_folder_inside_the_sandbox() {
        use lumen_common::sandbox::{Support, scoped_level, support};

        let _level = scoped_level(Level::Workspace);
        let root = temp_root("confined");
        std::fs::create_dir(root.join("sub")).unwrap();
        let env = [("LD_PRELOAD", "x"), ("LUMEN_TASK_ID", "other"), ("-u", "y")]
            .map(|(name, value)| (name.to_owned(), value.to_owned()));
        let (program, args) = with_env_inside("sh".into(), vec!["-c".into()], &env);
        assert_eq!(program, "/usr/bin/env");
        assert_eq!(args, ["--", "LD_PRELOAD=x", "-u=y", "sh", "-c"]);
        if matches!(support(), Support::Unavailable(_)) {
            return;
        }
        let mut terminals = Terminals::default();
        let cwd = root.join("sub");
        let id = terminals
            .create(
                &root,
                &json!({
                    "command": "sh",
                    "args": ["-c", "echo \"$GREETING in ${PWD##*/}\""],
                    "env": [{"name": "GREETING", "value": "hello"}],
                    "cwd": cwd.to_str().unwrap(),
                }),
            )
            .unwrap();
        lumen_common::testutil::wait_for("the command and its words", || {
            terminals.exit_of(&id).unwrap().is_some()
                && terminals.output(&id).unwrap()["output"] != ""
        });
        assert_eq!(terminals.output(&id).unwrap()["output"], "hello in sub\n");
    }
}
