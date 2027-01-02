//! Running a shell script in a directory with a deadline and capped output. The git panels are
//! written as POSIX scripts (quoting, `unset`, functions, `if`), which `cmd` cannot run: Unix
//! hands them to the user shell; Windows to the `sh` that ships with Git.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Most bytes kept per stream; long histories and diffs must not be cut short.
const OUTPUT_LIMIT: usize = 16 * 1024 * 1024;
const WAIT_POLL: Duration = Duration::from_millis(15);
const READER_GRACE: Duration = Duration::from_millis(500);
const READER_RECV: Duration = Duration::from_millis(700);
const PIPE_HELD_NOTE: &str = "[output may be incomplete: a background process kept the pipe open]";

/// A capped stream buffer: past `limit` bytes it keeps the first quarter and the last three
/// quarters and says how much it dropped: a failing build reports at the end.
#[derive(Debug)]
pub struct Ends {
    head_room: usize,
    tail_room: usize,
    head: Vec<u8>,
    tail: std::collections::VecDeque<u8>,
    omitted: usize,
}

impl Ends {
    #[must_use]
    pub fn new(limit: usize) -> Self {
        let head_room = limit / 4;
        Self {
            head_room,
            tail_room: limit - head_room,
            head: Vec::new(),
            tail: std::collections::VecDeque::new(),
            omitted: 0,
        }
    }

    pub fn push(&mut self, chunk: &[u8]) {
        let room = self
            .head_room
            .saturating_sub(self.head.len())
            .min(chunk.len());
        self.head.extend_from_slice(&chunk[..room]);
        self.tail.extend(&chunk[room..]);
        let excess = self.tail.len().saturating_sub(self.tail_room);
        self.omitted += excess;
        self.tail.drain(..excess);
    }

    #[must_use]
    pub fn text(&self) -> String {
        let tail: Vec<u8> = self.tail.iter().copied().collect();
        if self.omitted == 0 {
            let whole = [self.head.as_slice(), &tail].concat();
            return String::from_utf8_lossy(&whole).into_owned();
        }
        // Start the tail on a character.
        let start = tail
            .iter()
            .position(|byte| byte & 0xC0 != 0x80)
            .unwrap_or(0);
        format!(
            "{}\n… [{} bytes omitted] …\n{}",
            String::from_utf8_lossy(&self.head).trim_end_matches('\u{fffd}'),
            self.omitted + start,
            String::from_utf8_lossy(&tail[start..])
        )
    }
}

/// Run an explicit user-requested command with the user's environment (needed for git/gh
/// credentials and SSH agent) but none of Lumen's own secrets, since it may run repository hooks:
/// `(exit code, stdout, stderr)`, with no exit code after a timeout. Model tool calls use the provider's scrubbed `run_shell_bounded` instead.
pub fn run_user_shell_bounded(
    root: &Path,
    command: &str,
    timeout: Duration,
) -> Result<(Option<i32>, String, String), String> {
    run_user_shell(root, command, Until::Timeout(timeout))
}

/// What ends a command before it ends itself.
#[derive(Clone, Copy)]
enum Until<'a> {
    Timeout(Duration),
    /// Set by the person. The command and its hooks get `SIGTERM` first.
    Cancel(&'a AtomicBool),
}

/// How long a cancelled command has to clean up before it is killed.
const CANCEL_GRACE: Duration = Duration::from_secs(10);

fn run_user_shell(
    root: &Path,
    command: &str,
    until: Until<'_>,
) -> Result<(Option<i32>, String, String), String> {
    if root.as_os_str().is_empty() {
        return Err("working directory is empty".to_string());
    }
    let root =
        crate::paths::canonicalize(root).map_err(|err| format!("could not resolve cwd: {err}"))?;
    let mut cmd = super::script_command("-c", command);
    cmd.current_dir(&root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("TERM", "dumb");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    super::withhold_lumen_secrets(&mut cmd);
    // These scripts run git on `root`, whatever repository Lumen was started from.
    super::clear_location_env(&mut cmd);
    super::apply_cwd_env(&mut cmd);
    let child = cmd
        .spawn()
        .map_err(|err| format!("run_command failed to spawn: {err}"))?;
    finish(child, until)
}

fn finish(mut child: Child, until: Until<'_>) -> Result<(Option<i32>, String, String), String> {
    #[cfg(unix)]
    let pid = child.id();
    // Windows has no process group to kill: a job ends what the command leaves behind.
    #[cfg(windows)]
    let job = super::contain(&child);
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("run_command pipes not set up".to_string());
    };
    let out = PipeReader::start(stdout);
    let err = PipeReader::start(stderr);
    let started = Instant::now();
    let end = loop {
        let waited = child.try_wait();
        if matches!(waited, Ok(None)) {
            match until {
                Until::Timeout(limit) if started.elapsed() < limit => {}
                Until::Cancel(flag) if !flag.load(Ordering::SeqCst) => {}
                Until::Timeout(_) => {
                    super::kill_tree(&mut child);
                    let _ = child.wait();
                    break Ok(None);
                }
                Until::Cancel(_) => {
                    super::end_child(&mut child, CANCEL_GRACE);
                    let _ = child.wait();
                    break Ok(None);
                }
            }
            thread::sleep(WAIT_POLL);
            continue;
        }
        break match waited {
            Ok(done) => Ok(done.and_then(|status| status.code())),
            // The wait failed: take the whole tree.
            Err(err) => {
                super::kill_tree(&mut child);
                let _ = child.wait();
                Err(format!("run_command wait failed: {err}"))
            }
        };
    };
    #[cfg(unix)]
    if let Ok(group) = i32::try_from(pid) {
        super::kill_groups(&[group]);
    }
    #[cfg(windows)]
    drop(job);
    let stdout = out.finish();
    let stderr = err.finish();
    Ok((end?, stdout, stderr))
}

struct PipeReader {
    kept: Arc<Mutex<Ends>>,
    closed: mpsc::Receiver<()>,
    handle: JoinHandle<()>,
}

impl PipeReader {
    fn start(mut pipe: impl Read + Send + 'static) -> Self {
        let kept = Arc::new(Mutex::new(Ends::new(OUTPUT_LIMIT)));
        let writer = Arc::clone(&kept);
        let (done, closed) = mpsc::channel();
        let handle = thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            while let Ok(read) = pipe.read(&mut chunk) {
                if read == 0 {
                    break;
                }
                writer
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(&chunk[..read]);
            }
            let _ = done.send(());
        });
        Self {
            kept,
            closed,
            handle,
        }
    }

    fn finish(self) -> String {
        let closed = self.closed.recv_timeout(READER_RECV).is_ok();
        let mut text = self
            .kept
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .text();
        let deadline = Instant::now() + READER_GRACE;
        while !self.handle.is_finished() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(2));
        }
        if self.handle.is_finished() {
            let _ = self.handle.join();
        }
        if !closed {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(PIPE_HELD_NOTE);
        }
        text
    }
}

/// `word` as one POSIX single-quoted word.
#[must_use]
pub fn shell_quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// `word` for a POSIX command line that a person reads: bare when no character needs quoting,
/// else [`shell_quote`]d.
#[must_use]
pub fn shell_word(word: &str) -> String {
    let plain =
        |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | ':' | '@' | '+');
    if !word.is_empty() && word.chars().all(plain) {
        return word.to_owned();
    }
    shell_quote(word)
}

/// Run `script` in `cwd`: `(exit code, stdout, stderr)`, with no exit code after a timeout.
pub fn run_posix_bounded(
    cwd: &Path,
    script: &str,
    timeout: Duration,
) -> Result<(Option<i32>, String, String), String> {
    #[cfg(not(windows))]
    {
        run_user_shell_bounded(cwd, script, timeout)
    }
    #[cfg(windows)]
    {
        windows::run_with_git_sh(cwd, script, Until::Timeout(timeout))
    }
}

/// [`run_posix_bounded`] with no deadline: the command ends itself or `cancel` is set, which
/// sends it and its hooks `SIGTERM` and gives them time to clean up. No exit code then.
pub fn run_posix_cancellable(
    cwd: &Path,
    script: &str,
    cancel: &AtomicBool,
) -> Result<(Option<i32>, String, String), String> {
    #[cfg(not(windows))]
    {
        run_user_shell(cwd, script, Until::Cancel(cancel))
    }
    #[cfg(windows)]
    {
        windows::run_with_git_sh(cwd, script, Until::Cancel(cancel))
    }
}

/// The `sh.exe` of the Git installation that `git` (`…\cmd\git.exe` or `…\mingw64\bin\git.exe`)
/// belongs to. `bin\sh.exe` comes first: it puts the MSYS tools on `PATH`.
#[cfg(any(windows, test))]
fn shell_beside(git: &Path) -> Option<std::path::PathBuf> {
    ["bin/sh.exe", "usr/bin/sh.exe"]
        .iter()
        .find_map(|relative| {
            git.ancestors()
                .skip(1)
                .map(|root| root.join(relative))
                .find(|sh| sh.is_file())
        })
}

#[cfg(windows)]
mod windows {
    use std::io::Write as _;
    use std::path::Path;
    use std::process::Stdio;
    use std::time::Duration;

    use crate::proc::{self, CaptureLimits, WaitOutcome};

    pub(super) fn run_with_git_sh(
        cwd: &Path,
        script: &str,
        until: super::Until<'_>,
    ) -> Result<(Option<i32>, String, String), String> {
        let path = proc::login_env::var_os("PATH").unwrap_or_default();
        let sh = proc::find_on_path("git", &path)
            .and_then(|git| super::shell_beside(&git))
            .ok_or_else(|| "sh.exe of Git for Windows was not found on PATH".to_owned())?;
        let cwd = crate::paths::canonicalize(cwd)
            .map_err(|err| format!("could not resolve cwd: {err}"))?;
        let mut command = proc::command(sh);
        command
            .arg("-s")
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("TERM", "dumb")
            // Keep git arguments as written; MSYS would rewrite ones that look like Unix paths.
            .env("MSYS_NO_PATHCONV", "1")
            .env("MSYS2_ARG_CONV_EXCL", "*");
        proc::withhold_lumen_secrets(&mut command);
        proc::clear_location_env(&mut command);
        let mut child = command
            .spawn()
            .map_err(|err| format!("could not start sh: {err}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            // The braces make `sh` parse the whole script before running any of it, so a
            // command that reads standard input cannot swallow the lines after it.
            if let Err(err) = write!(stdin, "{{\n{script}\n}} </dev/null\n") {
                proc::kill_tree(&mut child);
                let _ = child.wait();
                return Err(format!("could not send the script to sh: {err}"));
            }
        }
        let timeout = match until {
            super::Until::Timeout(limit) => limit,
            super::Until::Cancel(_) => return super::finish(child, until),
        };
        let captured = proc::capture(
            &mut child,
            CaptureLimits {
                timeout,
                max_bytes: super::OUTPUT_LIMIT,
                grace: Duration::from_millis(700),
                timeout_grace: Duration::from_millis(500),
            },
        );
        let code = match captured.outcome {
            WaitOutcome::Exited(status) => status.code(),
            WaitOutcome::TimedOut => None,
            WaitOutcome::Failed(err) => return Err(format!("could not wait for sh: {err}")),
        };
        Ok((
            code,
            String::from_utf8_lossy(&captured.stdout).into_owned(),
            String::from_utf8_lossy(&captured.stderr).into_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_finished_shell_command_starts_no_other_program() {
        // In a process of its own, where the count is that of this test alone.
        if crate::testutil::rerun_with_env(
            module_path!(),
            "a_finished_shell_command_starts_no_other_program",
            &[],
        ) {
            return;
        }
        let dir = crate::testutil::TestDir::new("one-start");
        let before = crate::proc::login_env::commands_made_for_tests();
        let ran = run_posix_bounded(&dir, "true", Duration::from_secs(60));
        assert_eq!(ran.map(|ran| ran.0), Ok(Some(0)));
        assert_eq!(
            crate::proc::login_env::commands_made_for_tests() - before,
            1
        );
    }

    #[test]
    fn shell_words_are_quoted_only_when_needed() {
        assert_eq!(shell_word("plain/path.rs"), "plain/path.rs");
        assert_eq!(shell_word("a b"), "'a b'");
        assert_eq!(shell_word("it's"), "'it'\\''s'");
        assert_eq!(shell_word(""), "''");
        assert_eq!(shell_quote("plain"), "'plain'");
    }

    #[test]
    fn a_long_stream_keeps_both_ends_and_counts_the_rest() {
        let mut data = b"first\n".to_vec();
        data.extend("é".repeat(10_000).bytes());
        data.extend_from_slice(b"\nerror: X");
        let ends = |bytes: &[u8], limit: usize| {
            let mut ends = Ends::new(limit);
            ends.push(bytes);
            ends.text()
        };
        let text = ends(&data[..], 101);
        assert!(text.starts_with("first\n"), "{text}");
        assert!(text.ends_with("error: X"), "{text}");
        assert!(text.contains("bytes omitted"));
        assert!(!text.contains('\u{fffd}'), "{text}");
        assert_eq!(ends(b"short", 100), "short");
    }

    #[test]
    fn git_sh_is_found_from_either_git_location() {
        let dir = crate::testutil::TestDir::with_prefix("lumen-git-sh", "layout");
        let sh = dir.join("bin").join("sh.exe");
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(&sh, b"").unwrap();
        for git in ["cmd/git.exe", "mingw64/bin/git.exe"] {
            assert_eq!(shell_beside(&dir.join(git)), Some(sh.clone()), "{git}");
        }
    }
}
