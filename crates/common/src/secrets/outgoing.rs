//! What git is about to commit or publish, scanned with [`super::scan`]. Blocking: call it from a
//! worker thread.

use std::borrow::Cow;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use super::scan::{Leak, scan_patch, scan_text};
use crate::proc::{CaptureLimits, WaitOutcome, capture, git_command, spawn_group};

/// Most patch bytes one scan reads.
const MAX_PATCH_BYTES: usize = 16 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(60);
/// Name under which commit messages are reported.
pub const COMMIT_MESSAGE: &str = "commit message";

/// What to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outgoing<'a> {
    /// The staged diff: what `git commit` records.
    Staged,
    /// Staged, unstaged and untracked: what `git add -A && git commit` would record.
    WorkTree,
    /// The commits `git push` sends from `HEAD`, with their messages: those the push remote does
    /// not have yet. Holds the remote the command names, when it names one.
    Push(Option<&'a str>),
}

/// The remote the arguments after `push` name, if they name one.
#[must_use]
pub fn named_remote<'a>(args: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg {
            "-o" | "--push-option" | "--receive-pack" | "--exec" => _ = args.next(),
            "--repo" => return args.next(),
            _ if arg.starts_with('-') => {
                if let Some(repo) = arg.strip_prefix("--repo=") {
                    return Some(repo);
                }
            }
            _ => return Some(arg),
        }
    }
    None
}

/// The findings and whether the size cap cut the scan short.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scan {
    pub leaks: Vec<Leak>,
    pub truncated: bool,
}

/// Options that keep the user's git config from changing what the scan reads.
const CONFIG: [&str; 14] = [
    "-c",
    "core.quotepath=false",
    "-c",
    "log.showRoot=true",
    "-c",
    "log.showSignature=false",
    "-c",
    "diff.submodule=short",
    "-c",
    "diff.orderFile=/dev/null",
    "-c",
    "diff.relative=false",
    "-c",
    "i18n.logOutputEncoding=UTF-8",
];
const PATCH: [&str; 6] = [
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--src-prefix=a/",
    "--dst-prefix=b/",
    "-U0",
];
/// Names of the added and changed files with their line counts; `-` marks what git calls binary.
const NUMSTAT: [&str; 4] = ["--numstat", "-z", "--no-renames", "--diff-filter=d"];

/// Scan what `what` names in the repository at `cwd`.
///
/// # Errors
/// Git could not be run or refused; the text says why. Callers that gate on the result must not
/// read an error as clean.
pub fn scan(cwd: &Path, what: Outgoing<'_>) -> Result<Scan, String> {
    let (top, _) = git(cwd, &["rev-parse", "--show-toplevel"])?;
    let top = Path::new(top.trim_end_matches(['\n', '\r']));
    let has_head = git(top, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok();
    let mut reader = Reader {
        top,
        out: Scan::default(),
        left: MAX_PATCH_BYTES,
    };
    match what {
        Outgoing::Staged => reader.diff("--cached")?,
        Outgoing::WorkTree => {
            reader.diff(if has_head { "HEAD" } else { "--cached" })?;
            reader.untracked()?;
        }
        Outgoing::Push(named) => {
            if has_head {
                reader.outgoing(&push_remote(top, named))?;
            }
        }
    }
    Ok(reader.out)
}

/// The remote a push from `HEAD` goes to, resolved as git does.
fn push_remote(top: &Path, named: Option<&str>) -> String {
    if let Some(named) = named {
        return named.to_owned();
    }
    let value = |args: &[&str]| {
        git(top, args)
            .ok()
            .map(|(text, _)| text.trim().to_owned())
            .filter(|text| !text.is_empty())
    };
    let branch = value(&["symbolic-ref", "--quiet", "--short", "HEAD"]);
    let of_branch = |key: &str| {
        let key = format!("branch.{}.{key}", branch.as_deref()?);
        value(&["config", "--get", &key])
    };
    of_branch("pushRemote")
        .or_else(|| value(&["config", "--get", "remote.pushDefault"]))
        .or_else(|| of_branch("remote"))
        .unwrap_or_else(|| "origin".to_owned())
}

struct Reader<'a> {
    top: &'a Path,
    out: Scan,
    /// Bytes of whole files still to be read.
    left: usize,
}

impl Reader<'_> {
    fn add_patch(&mut self, (patch, truncated): (String, bool)) {
        self.out.leaks.extend(scan_patch(&patch));
        self.out.truncated |= truncated;
    }

    /// `git diff <against>`: the added lines, and whole the files git shows no lines of.
    fn diff(&mut self, against: &str) -> Result<(), String> {
        let patch = git(
            self.top,
            &[&["diff"][..], &PATCH, &[against, "--"]].concat(),
        )?;
        self.add_patch(patch);
        let (list, truncated) = git(
            self.top,
            &[&["diff"][..], &NUMSTAT, &[against, "--"]].concat(),
        )?;
        self.out.truncated |= truncated;
        for (_, path) in unshown(&list) {
            if against == "--cached" {
                self.blob(&format!(":{path}"), path)?;
            } else {
                self.file(path);
            }
        }
        Ok(())
    }

    /// The commits no ref of `remote` holds. A remote without fetched refs holds none.
    fn outgoing(&mut self, remote: &str) -> Result<(), String> {
        let others = format!("--remotes={remote}");
        let range = ["HEAD", "--not", &others, "--"];
        let log = ["log", "--no-show-signature", "--diff-merges=remerge"];
        // Every commit's own lines: a secret added and removed again still goes out.
        let patch = git(
            self.top,
            &[&log[..], &["--format=commit %H"], &PATCH, &range].concat(),
        )?;
        self.add_patch(patch);
        let (list, truncated) = git(
            self.top,
            &[&log[..], &["--format=%x01%H"], &NUMSTAT, &range].concat(),
        )?;
        self.out.truncated |= truncated;
        for (rev, path) in unshown(&list) {
            self.blob(&format!("{rev}:{path}"), path)?;
        }
        let messages = ["log", "--no-show-signature", "--format=%B"];
        let (text, truncated) = git(self.top, &[&messages[..], &range].concat())?;
        self.out.truncated |= truncated;
        scan_text(COMMIT_MESSAGE, 1, &text, &mut self.out.leaks);
        Ok(())
    }

    /// Whether `size` more bytes may be read; counts them.
    fn take(&mut self, size: u64) -> bool {
        match usize::try_from(size)
            .ok()
            .and_then(|size| self.left.checked_sub(size))
        {
            Some(left) => {
                self.left = left;
                true
            }
            None => {
                self.out.truncated = true;
                false
            }
        }
    }

    /// Scan a stored object whole. A submodule entry has no blob and is skipped.
    fn blob(&mut self, spec: &str, path: &str) -> Result<(), String> {
        let Ok((size, _)) = git(self.top, &["cat-file", "-s", spec]) else {
            return Ok(());
        };
        if !self.take(size.trim().parse().unwrap_or(u64::MAX)) {
            return Ok(());
        }
        if git(self.top, &["cat-file", "-t", spec])?.0.trim() == "blob" {
            let (bytes, _) = git_bytes(self.top, &["cat-file", "blob", spec])?;
            self.bytes(path, &bytes);
        }
        Ok(())
    }

    /// Scan a regular file of the work tree whole.
    fn file(&mut self, name: &str) {
        let path = self.top.join(name);
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            return;
        };
        if !meta.is_file() || !self.take(meta.len()) {
            return;
        }
        match std::fs::read(&path) {
            Ok(bytes) => self.bytes(name, &bytes),
            // Not read is not clean.
            Err(_) => self.out.truncated = true,
        }
    }

    fn bytes(&mut self, path: &str, bytes: &[u8]) {
        if let Some(text) = decode(bytes) {
            scan_text(path, 1, &text, &mut self.out.leaks);
        }
    }

    fn untracked(&mut self) -> Result<(), String> {
        let (list, truncated) = git(
            self.top,
            &["ls-files", "--others", "--exclude-standard", "-z"],
        )?;
        self.out.truncated |= truncated;
        for name in list.split('\0').filter(|name| !name.is_empty()) {
            self.file(name);
        }
        Ok(())
    }
}

/// The `(commit, path)` of the `-z` numstat entries git counts no lines for. The commit comes from
/// a `\x01<id>` record and is empty for a diff.
fn unshown(list: &str) -> Vec<(&str, &str)> {
    let mut rev = "";
    let mut out = Vec::new();
    for record in list.split('\0') {
        let record = record.trim_start_matches('\n');
        if let Some(id) = record.strip_prefix('\u{1}') {
            rev = id;
        } else if let Some(path) = record.strip_prefix("-\t-\t") {
            out.push((rev, path));
        }
    }
    out
}

/// File bytes as text: UTF-16 by its byte order mark, anything else as UTF-8 read leniently.
/// `None` for what holds a NUL byte, which is a real binary.
fn decode(bytes: &[u8]) -> Option<Cow<'_, str>> {
    let wide = match bytes {
        [0xff, 0xfe, rest @ ..] => Some((rest, u16::from_le_bytes as fn([u8; 2]) -> u16)),
        [0xfe, 0xff, rest @ ..] => Some((rest, u16::from_be_bytes as fn([u8; 2]) -> u16)),
        _ => None,
    };
    if let Some((rest, unit)) = wide {
        let units = rest.as_chunks::<2>().0.iter().map(|pair| unit(*pair));
        let text = char::decode_utf16(units)
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect();
        return Some(Cow::Owned(text));
    }
    (!bytes.contains(&0)).then(|| String::from_utf8_lossy(bytes))
}

/// Standard output of `git <args>` as text, cut at the cap.
fn git(cwd: &Path, args: &[&str]) -> Result<(String, bool), String> {
    git_bytes(cwd, args)
        .map(|(out, truncated)| (String::from_utf8_lossy(&out).into_owned(), truncated))
}

fn git_bytes(cwd: &Path, args: &[&str]) -> Result<(Vec<u8>, bool), String> {
    let mut command = git_command();
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
    ] {
        command.env_remove(name);
    }
    command
        .args(CONFIG)
        .args(args)
        .current_dir(cwd)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = spawn_group(&mut command).map_err(|e| e.to_string())?;
    let done = capture(
        &mut child,
        CaptureLimits {
            timeout: TIMEOUT,
            max_bytes: MAX_PATCH_BYTES,
            grace: Duration::from_secs(5),
            timeout_grace: Duration::from_secs(1),
        },
    );
    match done.outcome {
        WaitOutcome::Exited(status) if status.success() && !done.incomplete => {
            Ok((done.stdout, done.stdout_truncated))
        }
        _ => Err(String::from_utf8_lossy(&done.stderr).trim().to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::temp_dir;

    fn run(cwd: &Path, args: &[&str]) {
        let mut all = vec!["-c", "user.name=t", "-c", "user.email=t@t"];
        all.extend(["-c", "commit.gpgsign=false"]);
        all.extend(args);
        git(cwd, &all).expect("git");
    }

    #[test]
    fn staged_worktree_and_outgoing_ranges_are_read() {
        let dir = temp_dir("outgoing");
        let secret = format!("glpat-{}", "Ab3Cd5Ef7Gh9Jk2Lm4Np6");
        run(&dir, &["init", "-q"]);
        std::fs::write(dir.join("a.txt"), "one\n").expect("write");
        run(&dir, &["add", "."]);
        run(&dir, &["commit", "-qm", "one"]);
        std::fs::write(dir.join("new.txt"), format!("{secret}\n")).expect("write");
        assert!(scan(&dir, Outgoing::Staged).expect("scan").leaks.is_empty());
        let found = scan(&dir, Outgoing::WorkTree).expect("scan").leaks;
        assert_eq!(found.len(), 1, "{found:?}");
        run(&dir, &["add", "."]);
        assert_eq!(scan(&dir, Outgoing::Staged).expect("scan").leaks.len(), 1);
        run(&dir, &["commit", "-qm", "two"]);
        run(&dir, &["rm", "-q", "new.txt"]);
        run(&dir, &["commit", "-qm", "three"]);
        // Removed again, still sent.
        let pushed = scan(&dir, Outgoing::Push(None)).expect("scan").leaks;
        assert_eq!(pushed.len(), 1, "{pushed:?}");
        assert_eq!(pushed[0].path, "new.txt");
    }

    fn key() -> String {
        format!("glpat-{}", "Ab3Cd5Ef7Gh9Jk2Lm4Np6")
    }

    fn commit(dir: &Path, name: &str, bytes: &[u8]) {
        std::fs::write(dir.join(name), bytes).expect("write");
        run(dir, &["add", "-A"]);
        run(dir, &["commit", "-qm", name]);
    }

    fn paths(dir: &Path, what: Outgoing<'_>) -> Vec<String> {
        let found = scan(dir, what).expect("scan");
        found.leaks.into_iter().map(|l| l.path).collect()
    }

    /// A repository with one commit, pushed to the bare `origin` beside it.
    fn cloned(tag: &str) -> (crate::testutil::TestDir, crate::testutil::TestDir) {
        let (dir, remote) = (temp_dir(tag), temp_dir(&format!("{tag}-remote")));
        run(&remote, &["init", "-q", "--bare"]);
        run(&dir, &["init", "-q", "-b", "main"]);
        commit(&dir, "a.txt", b"one\n");
        let url = remote.to_string_lossy().into_owned();
        run(&dir, &["remote", "add", "origin", &url]);
        run(&dir, &["push", "-qu", "origin", "main"]);
        (dir, remote)
    }

    #[test]
    fn what_the_push_remote_already_has_is_not_reported() {
        let (dir, _remote) = cloned("range");
        run(&dir, &["checkout", "-qb", "feature"]);
        commit(&dir, "f.txt", b"f\n");
        run(&dir, &["push", "-qu", "origin", "feature"]);
        // Somebody else's key reaches `origin/main` and is merged into the feature branch.
        run(&dir, &["checkout", "-q", "main"]);
        commit(&dir, "theirs.txt", key().as_bytes());
        run(&dir, &["push", "-q", "origin", "main"]);
        run(&dir, &["checkout", "-q", "feature"]);
        run(&dir, &["merge", "-q", "--no-edit", "main"]);
        assert!(paths(&dir, Outgoing::Push(None)).is_empty());
        // Another remote does not have it, so pushing there does publish it.
        let public = temp_dir("range-public");
        run(&public, &["init", "-q", "--bare"]);
        let url = public.to_string_lossy().into_owned();
        run(&dir, &["remote", "add", "public", &url]);
        assert_eq!(paths(&dir, Outgoing::Push(Some("public"))), ["theirs.txt"]);
        run(&dir, &["config", "branch.feature.pushRemote", "public"]);
        assert_eq!(paths(&dir, Outgoing::Push(None)), ["theirs.txt"]);
    }

    #[test]
    fn config_that_hides_the_first_commit_does_not_hide_it_from_the_scan() {
        let dir = temp_dir("root");
        run(&dir, &["init", "-q"]);
        run(&dir, &["config", "log.showRoot", "false"]);
        run(&dir, &["config", "diff.orderFile", "missing"]);
        commit(&dir, "first.txt", key().as_bytes());
        assert_eq!(paths(&dir, Outgoing::Push(None)), ["first.txt"]);
    }

    #[test]
    fn files_git_calls_binary_are_read_unless_they_hold_nul() {
        let (dir, _remote) = cloned("binary");
        std::fs::write(dir.join(".gitattributes"), "*.env -diff\n*.dat binary\n").expect("write");
        std::fs::write(dir.join("k.env"), key()).expect("write");
        std::fs::write(dir.join("k.dat"), key()).expect("write");
        std::fs::write(dir.join("real.bin"), format!("\0{}", key())).expect("write");
        run(&dir, &["add", "-A"]);
        assert_eq!(paths(&dir, Outgoing::Staged), ["k.dat", "k.env"]);
        assert_eq!(paths(&dir, Outgoing::WorkTree), ["k.dat", "k.env"]);
        run(&dir, &["commit", "-qm", "attrs"]);
        assert_eq!(paths(&dir, Outgoing::Push(None)), ["k.dat", "k.env"]);
    }

    #[test]
    fn untracked_files_in_other_encodings_are_read() {
        let (dir, _remote) = cloned("encodings");
        std::fs::write(
            dir.join("latin.txt"),
            [b"caf\xe9 ", key().as_bytes()].concat(),
        )
        .expect("write");
        let mut wide = vec![0xff, 0xfe];
        wide.extend(key().encode_utf16().flat_map(u16::to_le_bytes));
        std::fs::write(dir.join("wide.txt"), wide).expect("write");
        assert_eq!(paths(&dir, Outgoing::WorkTree), ["latin.txt", "wide.txt"]);
    }
}
