//! The git side of the dialog: reading what was typed, and the clone and init workers.

use super::*;

/// The folder name a clone of `url` gets: the last path segment without `.git`.
#[must_use]
pub fn repo_name_from_url(url: &str) -> Option<String> {
    let trimmed = url.trim().trim_end_matches(['/', '\\']);
    let tail = trimmed
        .rsplit(['/', ':', '\\'])
        .find(|part| !part.is_empty())?;
    let name = tail.strip_suffix(".git").unwrap_or(tail);
    let name = name.trim();
    (!name.is_empty() && name != "." && name != "..").then(|| name.to_owned())
}

/// Whether `url` looks like something `git clone` takes: a scheme URL, an scp-like `host:path`
/// or an absolute / home-relative path.
#[must_use]
pub fn looks_like_git_url(url: &str) -> bool {
    let url = url.trim();
    if url.is_empty() || url.starts_with('-') || url.chars().any(char::is_whitespace) {
        return false;
    }
    if let Some((scheme, rest)) = url.split_once("://") {
        return matches!(scheme, "http" | "https" | "ssh" | "git" | "file") && !rest.is_empty();
    }
    if url.starts_with('/') || url.starts_with("~/") || url.starts_with("./") {
        return true;
    }
    // `git@github.com:owner/repo.git`
    url.split_once(':')
        .is_some_and(|(host, path)| !host.is_empty() && !path.is_empty() && !host.contains('/'))
}

/// `Receiving objects:  45% (45/100), 1.2 MiB | 2 MiB/s` -> (`Receiving objects`, 45).
#[must_use]
pub fn parse_clone_progress(line: &str) -> Option<(String, u8)> {
    let line = line.trim().strip_prefix("remote:").unwrap_or(line).trim();
    let (phase, rest) = line.split_once(':')?;
    let percent: String = rest
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    if percent.is_empty() || !rest.trim_start()[percent.len()..].starts_with('%') {
        return None;
    }
    Some((
        phase.trim().to_owned(),
        percent.parse::<u8>().ok()?.min(100),
    ))
}

/// A catalog message by a computed id (the id-literal lint only reads literal ids).
pub(super) fn catalog_text(id: &str) -> String {
    lumen_i18n::tr(id)
}

/// The message for a failed `git clone`, from the last lines git printed.
pub(super) fn clone_error(tail: &[String]) -> String {
    let text = tail.join("\n").to_lowercase();
    let id = if text.contains("authentication failed")
        || text.contains("could not read username")
        || text.contains("permission denied")
        || text.contains("terminal prompts disabled")
    {
        "addrepo.err.auth"
    } else if text.contains("not found") || text.contains("does not appear to be a git repository")
    {
        "addrepo.err.not_found"
    } else if text.contains("could not resolve host")
        || text.contains("unable to access")
        || text.contains("connection timed out")
        || text.contains("network is unreachable")
    {
        "addrepo.err.network"
    } else if text.contains("already exists and is not an empty") {
        "addrepo.err.exists"
    } else {
        return tail
            .iter()
            .rev()
            .find(|line| !line.trim().is_empty())
            .map_or_else(
                || lumen_i18n::tr("addrepo.err.failed"),
                |line| line.trim().trim_start_matches("fatal: ").to_owned(),
            );
    };
    catalog_text(id)
}

/// A clone that runs this long is stopped; a hung remote must not hold the worker forever.
pub(super) const CLONE_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// Progress lines waiting for the clone worker. A full queue holds the reader, and with it git's
/// stderr pipe: a chatty remote cannot fill memory, and no line is lost.
pub(super) const PROGRESS_QUEUE: usize = 64;
/// Longest stderr line kept; the rest of a longer one is dropped.
pub(super) const MAX_PROGRESS_LINE: usize = 4096;

/// Read git's stderr on a thread of its own. Git rewrites its progress line with `\r`: split on
/// both separators. Drop the receiver before joining, or a full queue never lets the thread end.
pub(super) fn progress_reader(
    mut stderr: impl Read + Send + 'static,
) -> (Receiver<String>, JoinHandle<()>) {
    let (sender, receiver) = mpsc::sync_channel::<String>(PROGRESS_QUEUE);
    let reader = std::thread::spawn(lumen_i18n::inherit(move || {
        let mut chunk = [0u8; 2048];
        let mut line = Vec::new();
        while let Ok(count) = stderr.read(&mut chunk) {
            if count == 0 {
                break;
            }
            for byte in &chunk[..count] {
                if *byte == b'\r' || *byte == b'\n' {
                    if !line.is_empty() {
                        if sender
                            .send(String::from_utf8_lossy(&line).into_owned())
                            .is_err()
                        {
                            return;
                        }
                        line.clear();
                    }
                } else if line.len() < MAX_PROGRESS_LINE {
                    line.push(*byte);
                }
            }
        }
        if !line.is_empty() {
            let _ = sender.send(String::from_utf8_lossy(&line).into_owned());
        }
    }));
    (receiver, reader)
}

/// Worker half of a new project: `git init` in the folder just made for it, which is removed
/// again when that fails or was cancelled.
pub(super) fn init_worker(dest: &Path, cancel: &AtomicBool) -> Result<PathBuf, String> {
    // Worker thread (see `add_repo_create`).
    let init = lumen_common::proc::git_command()
        .arg("-C")
        .arg(dest)
        .args(["init", "-q", "-b", "main"])
        .stdin(Stdio::null())
        .output();
    let failed = match init {
        _ if cancel.load(Ordering::Relaxed) => {
            let _ = std::fs::remove_dir_all(dest);
            return Err(lumen_i18n::tr("addrepo.err.cancelled"));
        }
        Ok(output) if output.status.success() => {
            return Ok(lumen_common::paths::canonicalize(dest).unwrap_or(dest.to_path_buf()));
        }
        Ok(output) => {
            let tail: Vec<String> = String::from_utf8_lossy(&output.stderr)
                .lines()
                .map(str::to_owned)
                .collect();
            clone_error(&tail)
        }
        Err(error) => error.to_string(),
    };
    let _ = std::fs::remove_dir(dest);
    Err(failed)
}

/// Worker half of a clone: run `git clone --progress`, publish phase and percentage, stop when
/// `cancel` is set (removing what the clone created).
pub(super) fn clone_worker(
    url: &str,
    dest: &Path,
    progress: &Mutex<(String, u8)>,
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    let existed = dest.exists();
    // Worker thread (see `add_repo_clone`).
    let mut command = lumen_common::proc::git_command();
    command
        .args(["clone", "--progress", "--"])
        .arg(url)
        .arg(dest)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    // Own process group: cancelling must also stop `git-remote-https` or `ssh`, which would
    // otherwise keep the stderr pipe open and block the reader join below.
    let mut child = lumen_common::proc::spawn_group(&mut command).map_err(|error| {
        lumen_i18n::tr_with("korean.msg.could_not_run_git_2", &[("error", &error)])
    })?;
    let started = std::time::Instant::now();
    let Some(stderr) = child.stderr.take() else {
        return Err(lumen_i18n::tr("addrepo.err.failed"));
    };
    let (receiver, reader) = progress_reader(stderr);
    let mut tail: Vec<String> = Vec::new();
    let status = loop {
        let timed_out = started.elapsed() >= CLONE_TIMEOUT;
        if cancel.load(Ordering::Relaxed) || timed_out {
            lumen_common::proc::kill_tree(&mut child);
            let _ = child.wait();
            drop(receiver);
            let _ = reader.join();
            if !existed {
                let _ = std::fs::remove_dir_all(dest);
            }
            return Err(lumen_i18n::tr(if timed_out {
                "addrepo.err.failed"
            } else {
                "addrepo.err.cancelled"
            }));
        }
        match receiver.recv_timeout(Duration::from_millis(80)) {
            Ok(line) => {
                if let Some(found) = parse_clone_progress(&line) {
                    if let Ok(mut slot) = progress.lock() {
                        *slot = found;
                    }
                } else {
                    tail.push(line);
                    if tail.len() > 6 {
                        tail.remove(0);
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                break child.wait().map_err(|error| error.to_string())?;
            }
        }
    };
    let _ = reader.join();
    if status.success() {
        Ok(lumen_common::paths::canonicalize(dest).unwrap_or_else(|_| dest.to_path_buf()))
    } else {
        if !existed {
            let _ = std::fs::remove_dir_all(dest);
        }
        Err(clone_error(&tail))
    }
}
