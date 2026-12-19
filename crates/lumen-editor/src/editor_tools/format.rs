//! External formatter runner with bounded time and output.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use lumen_core::proc::{WaitOutcome, read_bounded, wait_bounded};

const MAX_FORMAT_OUTPUT_BYTES: usize = 1024 * 1024;
const MAX_FORMAT_TIMEOUT: Duration = Duration::from_secs(10);
/// Edition for a Rust file that no manifest or `rustfmt.toml` above it names.
const DEFAULT_RUST_EDITION: &str = "2024";

/// Formatter command and arguments for a file path, if one is configured.
pub(super) fn formatter_for_path(path: &Path) -> Option<(String, Vec<String>)> {
    let extension = path.extension().and_then(|ext| ext.to_str())?;
    if extension.eq_ignore_ascii_case("rs") {
        Some((
            "rustfmt".to_string(),
            vec![
                "--edition".to_string(),
                rust_edition(path),
                "--emit".to_string(),
                "stdout".to_string(),
            ],
        ))
    } else if extension.eq_ignore_ascii_case("json") {
        Some((
            "python3".to_string(),
            // `json.tool` escapes every non-ASCII character (`\uD55C`) unless told not to.
            vec![
                "-m".to_string(),
                "json.tool".to_string(),
                "--no-ensure-ascii".to_string(),
            ],
        ))
    } else {
        None
    }
}

/// The Rust edition `path` is written in: a `rustfmt.toml` above it, else the nearest package
/// manifest (following `edition.workspace = true` to the workspace manifest), else the newest.
/// `rustfmt --edition` overrides the project's own configuration, so a fixed value would
/// reject or reformat code from older editions (`gen` is an identifier before 2024).
fn rust_edition(path: &Path) -> String {
    let mut dir = path.parent();
    while let Some(current) = dir {
        for name in ["rustfmt.toml", ".rustfmt.toml"] {
            if let Some(edition) = toml_value(&current.join(name), None, "edition") {
                return edition;
            }
        }
        let manifest = current.join("Cargo.toml");
        if manifest.is_file() {
            return match toml_value(&manifest, Some("package"), "edition") {
                Some(edition) => edition,
                None if inherits_edition(&manifest) => current
                    .ancestors()
                    .skip(1)
                    .find_map(|ancestor| {
                        toml_value(
                            &ancestor.join("Cargo.toml"),
                            Some("workspace.package"),
                            "edition",
                        )
                    })
                    .unwrap_or_else(|| DEFAULT_RUST_EDITION.to_owned()),
                None => DEFAULT_RUST_EDITION.to_owned(),
            };
        }
        dir = current.parent();
    }
    DEFAULT_RUST_EDITION.to_owned()
}

/// `edition.workspace = true` in the manifest's `[package]` table.
fn inherits_edition(manifest: &Path) -> bool {
    toml_value(manifest, Some("package"), "edition.workspace").as_deref() == Some("true")
}

/// The unquoted value of `key = value` in `[section]` (or before any table when `section` is
/// `None`) of a TOML file; a line scan, enough for these two well-known flat keys.
fn toml_value(file: &Path, section: Option<&str>, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(file).ok()?;
    let mut current: Option<&str> = None;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if let Some(table) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            current = Some(table.trim());
        } else if current == section
            && let Some((name, value)) = line.split_once('=')
            && name.trim() == key
        {
            return Some(value.trim().trim_matches(['"', '\'']).to_owned());
        }
    }
    None
}

/// Split a configured formatter command line into program and arguments, honouring single
/// and double quotes and backslash escapes. No shell is involved.
pub fn split_command_line(command: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut any = false;
    for ch in command.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            any = true;
            continue;
        }
        if ch == '\\' && quote != Some('\'') {
            escaped = true;
            continue;
        }
        if let Some(active) = quote {
            if ch == active {
                quote = None;
            } else {
                current.push(ch);
            }
            any = true;
            continue;
        }
        match ch {
            '\'' | '"' => {
                quote = Some(ch);
                any = true;
            }
            ch if ch.is_whitespace() => {
                if any {
                    tokens.push(std::mem::take(&mut current));
                    any = false;
                }
            }
            other => {
                current.push(other);
                any = true;
            }
        }
    }
    if quote.is_some() {
        return Err("unterminated quote in formatter command".into());
    }
    if escaped {
        current.push('\\');
    }
    if any {
        tokens.push(current);
    }
    Ok(tokens)
}

/// Run a user-configured formatter command for `file` under `workspace`, feeding the buffer on
/// stdin and reading the formatted text from stdout. `{file}` expands to the absolute path and
/// `{relative}` to the workspace-relative path.
pub fn format_with_command(
    command_line: &str,
    file: &Path,
    workspace: &Path,
    text: &str,
    timeout: Duration,
) -> Result<Option<String>, String> {
    let tokens = split_command_line(command_line)?;
    let Some((program, args)) = tokens.split_first() else {
        return Ok(None);
    };
    let absolute = file.to_string_lossy().into_owned();
    let relative = file
        .strip_prefix(workspace)
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|_| absolute.clone());
    let expanded: Vec<String> = args
        .iter()
        .map(|arg| {
            arg.replace("{file}", &absolute)
                .replace("{relative}", &relative)
        })
        .collect();
    let cwd = workspace.is_dir().then_some(workspace);
    run_formatter_command(program, &expanded, text, cwd, timeout).map(Some)
}

/// Format `text` using the configured formatter for `path`.
///
/// Returns `Ok(None)` when no formatter is configured. The run is capped at
/// 10 seconds and 1 MiB of captured output; non-zero exits return `Err` with
/// stderr.
pub fn format_text(path: &Path, text: &str, timeout: Duration) -> Result<Option<String>, String> {
    let Some((command, args)) = formatter_for_path(path) else {
        return Ok(None);
    };
    let cwd = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty() && parent.is_dir());
    run_formatter_command(&command, &args, text, cwd, timeout).map(Some)
}

#[cfg(test)]
/// Read `path` (relative to `cwd` when needed) and format it with the
/// configured formatter, returning the formatted text.
pub(super) fn run_formatter(cwd: &Path, path: &Path, timeout: Duration) -> Result<String, String> {
    let Some((command, args)) = formatter_for_path(path) else {
        return Err(format!("no formatter configured for {}", path.display()));
    };
    let file_path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    };
    let text = std::fs::read_to_string(&file_path)
        .map_err(|err| format!("read {}: {err}", file_path.display()))?;
    let run_cwd = file_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty() && parent.is_dir());
    run_formatter_command(&command, &args, &text, run_cwd, timeout)
}

const JOIN_GRACE: Duration = Duration::from_millis(250);

#[cfg(test)]
static ACTIVE_HELPERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
struct HelperGuard;

#[cfg(test)]
impl Drop for HelperGuard {
    fn drop(&mut self) {
        ACTIVE_HELPERS.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

#[cfg(test)]
#[cfg(unix)]
fn active_helpers() -> usize {
    ACTIVE_HELPERS.load(std::sync::atomic::Ordering::SeqCst)
}

fn spawn_helper<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> thread::JoinHandle<T> {
    #[cfg(test)]
    ACTIVE_HELPERS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    thread::spawn(move || {
        #[cfg(test)]
        let _guard = HelperGuard;
        work()
    })
}

/// Join a helper without spawning a waiter thread; `None` when it did not finish in `grace`.
fn join_helper<T: Send + 'static>(handle: thread::JoinHandle<T>, grace: Duration) -> Option<T> {
    lumen_core::jobs::join_within(handle, grace)
}

/// Kill descendants left in the child's process group so pipe readers can reach EOF.
fn kill_descendants(pid: u32) {
    #[cfg(unix)]
    if let Ok(pgid) = i32::try_from(pid) {
        lumen_core::proc::kill_groups(&[pgid]);
    }
    #[cfg(not(unix))]
    let _ = pid;
}

fn run_formatter_command(
    command: &str,
    args: &[String],
    input: &str,
    cwd: Option<&Path>,
    timeout: Duration,
) -> Result<String, String> {
    let mut cmd = Command::new(command);
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let mut child = lumen_core::proc::spawn_group(&mut cmd)
        .map_err(|err| format!("failed to start formatter `{command}`: {err}"))?;
    let Some(mut stdin) = child.stdin.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("formatter `{command}` stdin pipe unavailable"));
    };
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("formatter `{command}` stdout pipe unavailable"));
    };
    let Some(stderr) = child.stderr.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("formatter `{command}` stderr pipe unavailable"));
    };
    let input_owned = input.to_string();
    let stdin_thread = spawn_helper(move || {
        let result = stdin
            .write_all(input_owned.as_bytes())
            .and_then(|()| stdin.flush());
        drop(stdin);
        result
    });
    let stdout_thread = spawn_helper(move || read_bounded(stdout, MAX_FORMAT_OUTPUT_BYTES));
    let stderr_thread = spawn_helper(move || read_bounded(stderr, MAX_FORMAT_OUTPUT_BYTES));

    let limit = timeout.min(MAX_FORMAT_TIMEOUT);
    let pid = child.id();
    let mut timed_out = false;
    let mut wait_error: Option<String> = None;
    let status = match wait_bounded(&mut child, limit) {
        WaitOutcome::Exited(status) => Some(status),
        WaitOutcome::TimedOut => {
            timed_out = true;
            None
        }
        WaitOutcome::Failed(err) => {
            wait_error = Some(format!("wait for formatter `{command}`: {err}"));
            None
        }
    };
    // A backgrounded grandchild can hold the pipes past the child's exit; kill the group so
    // the helpers see EOF, then join them with a bounded poll (no extra waiter thread).
    kill_descendants(pid);

    let stdin_result = match join_helper(stdin_thread, JOIN_GRACE) {
        Some(result) => result,
        None => {
            return Err(format!(
                "formatter `{command}` stdin writer failed or timed out"
            ));
        }
    };
    let (stdout_bytes, stdout_exceeded) = join_helper(stdout_thread, JOIN_GRACE)
        .ok_or_else(|| format!("formatter `{command}` stdout reader timed out"))?;
    let (stderr_bytes, _stderr_exceeded) = join_helper(stderr_thread, JOIN_GRACE)
        .ok_or_else(|| format!("formatter `{command}` stderr reader timed out"))?;

    if timed_out {
        return Err(format!(
            "formatter `{command}` timed out after {:.1}s",
            limit.as_secs_f64()
        ));
    }
    if let Some(err) = wait_error {
        return Err(err);
    }
    let Some(status) = status else {
        return Err(format!("formatter `{command}` did not report exit status"));
    };
    match stdin_result {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::BrokenPipe => {}
        Err(err) => {
            return Err(format!("write input to formatter `{command}`: {err}"));
        }
    }
    if stdout_exceeded {
        return Err(format!("formatter `{command}` output exceeded 1 MiB"));
    }
    let stdout_text = String::from_utf8_lossy(&stdout_bytes).into_owned();
    let stderr_text = String::from_utf8_lossy(&stderr_bytes).trim().to_string();
    if !status.success() {
        let detail = if stderr_text.is_empty() {
            format!("exit status {status}")
        } else {
            format!("exit status {status}: {stderr_text}")
        };
        return Err(format!("formatter `{command}` failed: {detail}"));
    }
    Ok(stdout_text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatter_selection_and_unknown_extension() {
        let rust = formatter_for_path(Path::new("src/main.rs"));
        assert!(rust.is_some());
        if let Some((command, args)) = rust {
            assert_eq!(command, "rustfmt");
            assert!(args.iter().any(|arg| arg == "--edition"));
            assert!(args.iter().any(|arg| arg == "2024"));
            assert!(args.iter().any(|arg| arg == "--emit"));
            assert!(args.iter().any(|arg| arg == "stdout"));
        }
        assert!(formatter_for_path(Path::new("data.json")).is_some());
        assert!(formatter_for_path(Path::new("notes.txt")).is_none());
        let unknown = format_text(Path::new("notes.txt"), "hello", Duration::from_secs(1));
        assert_eq!(unknown, Ok(None));
        let run_unknown = run_formatter(
            Path::new("/tmp"),
            Path::new("notes.txt"),
            Duration::from_secs(1),
        );
        assert!(run_unknown.is_err());
    }

    #[test]
    fn json_format_text_when_python3_available() {
        let available = Command::new("python3")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        assert!(
            available,
            "python3 is required for the JSON formatter tests"
        );
        let result = format_text(
            Path::new("fixture.json"),
            "{\"a\":1}",
            Duration::from_secs(60),
        );
        let formatted = result.ok().flatten();
        assert!(formatted.is_some());
        if let Some(text) = formatted {
            assert!(text.contains("\"a\""));
            assert!(text.contains(": 1"));
        }
    }

    /// Scratch directory removed on drop.
    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "lumen-editor-format-{tag}-{}-{:?}",
                std::process::id(),
                thread::current().id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            assert!(std::fs::create_dir_all(&dir).is_ok());
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn edition_arg(path: &Path) -> Option<String> {
        let (_, args) = formatter_for_path(path)?;
        let at = args.iter().position(|arg| arg == "--edition")?;
        args.get(at + 1).cloned()
    }

    #[test]
    fn rustfmt_edition_follows_the_package_not_a_hard_coded_2024() {
        let scratch = Scratch::new("edition");
        let pkg = scratch.0.join("pkg");
        assert!(std::fs::create_dir_all(pkg.join("src")).is_ok());
        assert!(
            std::fs::write(
                pkg.join("Cargo.toml"),
                "[package]\nname = \"x\"\nedition = \"2021\"\n\n[dependencies]\nedition = \"1999\"\n"
            )
            .is_ok()
        );
        assert_eq!(
            edition_arg(&pkg.join("src/main.rs")).as_deref(),
            Some("2021")
        );
        // No manifest anywhere above: the current edition.
        assert_eq!(
            edition_arg(Path::new("/no/such/dir/x.rs")).as_deref(),
            Some("2024")
        );
    }

    #[test]
    fn rustfmt_edition_is_inherited_from_the_workspace_manifest() {
        let scratch = Scratch::new("ws-edition");
        let member = scratch.0.join("crates/m");
        assert!(std::fs::create_dir_all(member.join("src")).is_ok());
        assert!(
            std::fs::write(
                scratch.0.join("Cargo.toml"),
                "[workspace]\nmembers = [\"crates/m\"]\n\n[workspace.package]\nedition = \"2018\"\n"
            )
            .is_ok()
        );
        assert!(
            std::fs::write(
                member.join("Cargo.toml"),
                "[package]\nname = \"m\"\nedition.workspace = true\n"
            )
            .is_ok()
        );
        assert_eq!(
            edition_arg(&member.join("src/lib.rs")).as_deref(),
            Some("2018")
        );
    }

    #[test]
    fn a_rustfmt_toml_edition_wins_over_the_manifest() {
        let scratch = Scratch::new("rustfmt-toml");
        assert!(std::fs::create_dir_all(scratch.0.join("src")).is_ok());
        assert!(
            std::fs::write(
                scratch.0.join("Cargo.toml"),
                "[package]\nedition = \"2021\"\n"
            )
            .is_ok()
        );
        assert!(std::fs::write(scratch.0.join("rustfmt.toml"), "edition = \"2018\"\n").is_ok());
        assert_eq!(
            edition_arg(&scratch.0.join("src/a.rs")).as_deref(),
            Some("2018")
        );
    }

    #[test]
    fn json_formatting_keeps_non_ascii_text_readable() {
        let available = Command::new("python3")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        assert!(
            available,
            "python3 is required for the JSON formatter tests"
        );
        let result = format_text(
            Path::new("ko.json"),
            "{\"name\":\"한글 ✓\",\"k\":[1,2]}",
            Duration::from_secs(60),
        );
        let text = result.ok().flatten().unwrap_or_default();
        assert!(text.contains("한글 ✓"), "escaped non-ASCII text: {text}");
        assert!(!text.contains("\\u"), "{text}");
    }

    #[cfg(unix)]
    fn sh(script: &str, input: &str, timeout: Duration) -> Result<String, String> {
        let args = ["-c".to_string(), script.to_string()];
        run_formatter_command("/bin/sh", &args, input, None, timeout)
    }

    #[cfg(unix)]
    #[test]
    fn formatter_command_roundtrips_stdin_and_reports_failures() {
        assert_eq!(
            sh("cat", "hello\n", Duration::from_secs(60)).as_deref(),
            Ok("hello\n")
        );
        let failed = sh("echo oops >&2; exit 3", "", Duration::from_secs(60));
        let Err(message) = failed else {
            panic!("expected failure");
        };
        assert!(
            message.contains("failed") && message.contains("oops"),
            "{message}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn formatter_command_times_out_and_caps_output() {
        // Ten minutes of sleep: returning at all proves the timeout fires.
        let timed_out = sh("sleep 600", "", Duration::from_millis(200));
        assert!(
            matches!(&timed_out, Err(m) if m.contains("timed out")),
            "{timed_out:?}"
        );

        let big = sh(
            "head -c 2097152 /dev/zero | tr '\\0' 'a'",
            "",
            Duration::from_secs(60),
        );
        assert!(
            matches!(&big, Err(m) if m.contains("exceeded 1 MiB")),
            "{big:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn formatter_command_tolerates_unread_stdin() {
        // The child exits without reading a large input: the writer sees a broken pipe.
        let input = "x".repeat(4 * 1024 * 1024);
        assert_eq!(
            sh("echo done", &input, Duration::from_secs(60)).as_deref(),
            Ok("done\n")
        );
    }
    #[cfg(unix)]
    #[test]
    fn formatter_kills_a_background_child_holding_its_pipe_and_joins_helpers() {
        let scratch = Scratch::new("bg");
        let pidfile = scratch.0.join("bg.pid");
        let script = format!("sleep 600 & echo $! > '{}'; echo done", pidfile.display());
        let out = run_formatter_command(
            "/bin/sh",
            &["-c".to_string(), script],
            "",
            None,
            Duration::from_secs(5),
        );
        assert_eq!(out.as_deref(), Ok("done\n"));
        let pid = std::fs::read_to_string(&pidfile)
            .unwrap_or_default()
            .trim()
            .to_owned();
        assert!(!pid.is_empty(), "background pid not written");
        let alive = || {
            Command::new("kill")
                .args(["-0", &pid])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
        };
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while alive() && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!alive(), "background child {pid} survived the formatter");
        assert_eq!(
            active_helpers(),
            0,
            "formatter helper thread outlived its call"
        );
        for _ in 0..50 {
            assert_eq!(
                sh("cat", "hello\n", Duration::from_secs(60)).as_deref(),
                Ok("hello\n")
            );
        }
        assert_eq!(active_helpers(), 0, "formatter helper threads leaked");
    }
}
