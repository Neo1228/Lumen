//! Read-only view of a workspace's uncommitted changes for the phone: the changed files and the
//! diff of one of them. Git runs with the repository's external diff, text conversion and file
//! monitor hooks switched off, on the server's request threads.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use lumen_common::proc::{self, CaptureLimits, WaitOutcome};
use serde::Serialize;

/// Most changed files listed.
const MAX_FILES: usize = 500;
/// Most bytes of one diff sent to the phone.
pub(crate) const MAX_DIFF_BYTES: usize = 256 * 1024;
const MAX_STATUS_BYTES: usize = 1024 * 1024;
const GIT_TIMEOUT: Duration = Duration::from_secs(20);
const GIT_GRACE: Duration = Duration::from_millis(500);

/// One changed file, path relative to the repository root with `/` separators.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ChangedFile {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    /// `modified`, `added`, `deleted`, `renamed`, `untracked` or `conflict`.
    pub status: &'static str,
    /// Lines added and removed; unknown for binary and untracked files.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<u64>,
}

/// The repository a workspace belongs to and its changes inside that folder.
#[derive(Debug)]
pub(crate) struct Changes {
    top: PathBuf,
    pub files: Vec<ChangedFile>,
    pub truncated: bool,
}

impl Changes {
    /// Leave out every file under `dir`: a repository that holds Lumen's data folder must not
    /// show the phone the restore copies kept there.
    pub(crate) fn hide(&mut self, dir: &Path) {
        let canonical = |path: &Path| {
            lumen_common::paths::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
        };
        let (top, dir) = (canonical(&self.top), canonical(dir));
        self.files.retain(|file| {
            let under = |name: &str| top.join(name).starts_with(&dir);
            !under(&file.path) && !file.old_path.as_deref().is_some_and(under)
        });
    }
}

/// The diff of one changed file.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct FileDiff {
    pub diff: String,
    pub binary: bool,
    pub truncated: bool,
    /// A credential file: its content never leaves the computer.
    pub blocked: bool,
}

impl FileDiff {
    fn blocked() -> Self {
        Self {
            diff: String::new(),
            binary: false,
            truncated: false,
            blocked: true,
        }
    }

    /// Mask credential-shaped values. A private key is withheld whole: in a diff its lines carry
    /// `+`/`-` prefixes, and a hunk may show only part of it.
    fn redacted(self) -> Self {
        if self.diff.contains("PRIVATE KEY-----") {
            return Self::blocked();
        }
        let diff = lumen_share::redact_text(&self.diff, None).0;
        Self {
            // Hidden and direction-changing characters are shown, as in the desktop's diff.
            diff: lumen_common::visible::reveal(&diff).into_owned(),
            ..self
        }
    }
}

/// Run `git -C dir args`; the exit status and stdout, `Err` when git could not run or hung.
fn git(dir: &Path, args: &[&str], cap: usize) -> Result<(bool, Vec<u8>, bool), String> {
    let mut command = Command::new(proc::resolve_program("git"));
    command
        .arg("-C")
        .arg(dir)
        .args(["-c", "core.quotepath=off", "-c", "core.fsmonitor=false"])
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = proc::spawn_group(&mut command).map_err(|err| format!("git: {err}"))?;
    let captured = proc::capture(
        &mut child,
        CaptureLimits {
            timeout: GIT_TIMEOUT,
            max_bytes: cap,
            grace: GIT_GRACE,
            timeout_grace: GIT_GRACE,
        },
    );
    match captured.outcome {
        WaitOutcome::Exited(status) => {
            Ok((status.success(), captured.stdout, captured.stdout_truncated))
        }
        WaitOutcome::TimedOut => Err("git: timed out".to_owned()),
        WaitOutcome::Failed(err) => Err(format!("git: {err}")),
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The changes under `root`; `Ok(None)` when `root` is not inside a git work tree.
pub(crate) fn changes(root: &Path) -> Result<Option<Changes>, String> {
    let (ok, stdout, _) = git(root, &["rev-parse", "--show-toplevel"], 16 * 1024)?;
    if !ok {
        return Ok(None);
    }
    let top = PathBuf::from(text(&stdout).trim_end_matches(['\n', '\r']));
    let (ok, status, cut) = git(
        root,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--",
            ".",
        ],
        MAX_STATUS_BYTES,
    )?;
    if !ok {
        return Err("git: status failed".to_owned());
    }
    let mut files = parse_status(&status);
    let truncated = cut || files.len() > MAX_FILES;
    files.truncate(MAX_FILES);
    // Fails before the first commit; the files are then listed without line counts.
    let (counted, numstat, _) = git(
        root,
        &[
            "diff",
            "--numstat",
            "-z",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "HEAD",
            "--",
            ".",
        ],
        MAX_STATUS_BYTES,
    )?;
    if counted {
        count_lines(&numstat, &mut files);
    }
    Ok(Some(Changes {
        top,
        files,
        truncated,
    }))
}

/// Parse `git status --porcelain=v1 -z`: `XY path`, then the old path of a rename or copy.
fn parse_status(bytes: &[u8]) -> Vec<ChangedFile> {
    let mut entries = bytes
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty());
    let mut files = Vec::new();
    while let Some(entry) = entries.next() {
        let (Some(code), Some(path)) = (entry.get(..2), entry.get(3..)) else {
            continue;
        };
        let renamed = code.contains(&b'R') || code.contains(&b'C');
        let old_path = if renamed {
            entries.next().map(text)
        } else {
            None
        };
        let status = match code {
            b"??" => "untracked",
            b"DD" | b"AA" => "conflict",
            _ if code.contains(&b'U') => "conflict",
            _ if renamed => "renamed",
            _ if code.contains(&b'D') => "deleted",
            _ if code.contains(&b'A') => "added",
            _ => "modified",
        };
        files.push(ChangedFile {
            path: text(path),
            old_path,
            status,
            added: None,
            removed: None,
        });
    }
    files
}

fn count_lines(numstat: &[u8], files: &mut [ChangedFile]) {
    for entry in numstat.split(|byte| *byte == 0) {
        let line = text(entry);
        let mut fields = line.splitn(3, '\t');
        let (Some(added), Some(removed), Some(path)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if let Some(file) = files.iter_mut().find(|file| file.path == path) {
            file.added = added.parse().ok();
            file.removed = removed.parse().ok();
        }
    }
}

/// The diff of `path`, which must be one of the listed changes; `Ok(None)` when it is not.
pub(crate) fn file_diff(changes: &Changes, path: &str) -> Result<Option<FileDiff>, String> {
    let Some(file) = changes.files.iter().find(|file| file.path == path) else {
        return Ok(None);
    };
    // The viewer and the agent tools refuse these files; so does the phone.
    let secret = |name: &str| lumen_common::secret_paths::is_secret_path(Path::new(name));
    if secret(&file.path) || file.old_path.as_deref().is_some_and(secret) {
        return Ok(Some(FileDiff::blocked()));
    }
    if file.status != "untracked" {
        let mut args = vec![
            "--literal-pathspecs",
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "-M",
            "HEAD",
            "--",
            file.path.as_str(),
        ];
        if let Some(old) = &file.old_path {
            args.push(old);
        }
        let (ok, stdout, truncated) = git(&changes.top, &args, MAX_DIFF_BYTES)?;
        if ok {
            let diff = text(&stdout);
            let binary = diff.lines().any(|line| line.starts_with("Binary files "));
            return Ok(Some(
                FileDiff {
                    diff,
                    binary,
                    truncated,
                    blocked: false,
                }
                .redacted(),
            ));
        }
        // No commit yet: nothing to compare with, so show the file as it is.
    }
    Ok(Some(
        new_file_diff(&changes.top.join(&file.path)).redacted(),
    ))
}

/// An untracked file as one added hunk. A symbolic link shows its target, never the content
/// behind it, which may lie outside the workspace.
fn new_file_diff(path: &Path) -> FileDiff {
    let empty = |binary| FileDiff {
        diff: String::new(),
        binary,
        truncated: false,
        blocked: false,
    };
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return empty(false);
    };
    if meta.is_symlink() {
        let target = std::fs::read_link(path)
            .map(|target| target.display().to_string())
            .unwrap_or_default();
        return FileDiff {
            diff: format!("@@ -0,0 +1 @@\n+{target}\n"),
            binary: false,
            truncated: false,
            blocked: false,
        };
    }
    if !meta.is_file() {
        return empty(false);
    }
    let Ok(file) = std::fs::File::open(path) else {
        return empty(false);
    };
    let (bytes, truncated) = proc::read_bounded(file, MAX_DIFF_BYTES);
    if bytes.contains(&0) {
        return empty(true);
    }
    let content = text(&bytes);
    let mut diff = format!("@@ -0,0 +1,{} @@\n", content.lines().count());
    for line in content.lines() {
        diff.push('+');
        diff.push_str(line);
        diff.push('\n');
    }
    FileDiff {
        diff,
        binary: false,
        truncated,
        blocked: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_files_and_values_never_leave_in_a_diff() -> Result<(), String> {
        let dir = crate::test_dir::TestDir::new("changes-secret")?;
        let key = format!("sk-{}", "b2".repeat(16));
        std::fs::write(dir.join(".env"), format!("API_KEY={key}\n")).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("main.rs"), format!("let k = \"{key}\";\n"))
            .map_err(|e| e.to_string())?;
        let file = |path: &str| ChangedFile {
            path: path.to_owned(),
            old_path: None,
            status: "untracked",
            added: None,
            removed: None,
        };
        let changes = Changes {
            top: dir.to_path_buf(),
            files: vec![file(".env"), file("main.rs")],
            truncated: false,
        };
        let env = file_diff(&changes, ".env")?.ok_or("no .env diff")?;
        assert!(env.blocked && env.diff.is_empty(), "{env:?}");
        let code = file_diff(&changes, "main.rs")?.ok_or("no code diff")?;
        assert!(!code.blocked && !code.diff.contains(&key), "{code:?}");
        Ok(())
    }

    #[test]
    fn restore_copies_in_a_repository_are_not_listed_or_shown() -> Result<(), String> {
        let dir = crate::test_dir::TestDir::new("changes-restore")?;
        let kept = dir.join("data").join("restore").join("bot-a").join("1-0");
        std::fs::create_dir_all(&kept).map_err(|e| e.to_string())?;
        std::fs::write(kept.join("0.before"), "old bytes").map_err(|e| e.to_string())?;
        let file = |path: &str| ChangedFile {
            path: path.to_owned(),
            old_path: None,
            status: "untracked",
            added: None,
            removed: None,
        };
        let mut changes = Changes {
            top: dir.to_path_buf(),
            files: vec![file("data/restore/bot-a/1-0/0.before"), file("main.rs")],
            truncated: false,
        };
        changes.hide(&dir.join("data").join("restore"));
        assert_eq!(changes.files, [file("main.rs")]);
        assert_eq!(
            file_diff(&changes, "data/restore/bot-a/1-0/0.before")?,
            None
        );
        Ok(())
    }

    #[test]
    fn status_entries_are_classified_and_renames_keep_the_old_path() {
        let files = parse_status(b" M a.rs\0?? new file.txt\0R  b.rs\0old.rs\0 D c\0UU d\0A  e\0");
        let seen: Vec<(&str, &str, Option<&str>)> = files
            .iter()
            .map(|file| (file.path.as_str(), file.status, file.old_path.as_deref()))
            .collect();
        assert_eq!(
            seen,
            [
                ("a.rs", "modified", None),
                ("new file.txt", "untracked", None),
                ("b.rs", "renamed", Some("old.rs")),
                ("c", "deleted", None),
                ("d", "conflict", None),
                ("e", "added", None),
            ]
        );
    }
}
