//! Desktop launch targets (`lumen <path>`, `lumen lumen://open?path=...&line=N`), single-instance
//! forwarding through the CLI queue and the desktop instance lock, and `--new-window` launches.
//!
//! The desktop lock is an advisory OS file lock on `desktop.lock` in the data directory. The
//! process that holds it opens target-less launches (the primary window); later plain launches
//! queue their target into `cli-queue.json` (the existing file-backed queue with
//! `cli-queue.lock`) and exit. `--new-window [path]` starts another independent window process:
//! it skips the desktop lock and is tracked in the shared window registry instead.

use std::ffi::OsString;
use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use lumen_companion::cli_queue::{self, CliRequest};

/// File in the data directory holding the desktop process lock.
pub const DESKTOP_LOCK_FILE: &str = "desktop.lock";

/// Launch flag asking for a new window process, optionally followed by a path or URL.
pub const NEW_WINDOW_FLAG: &str = "--new-window";

/// Document extensions the OS "Open With" associations claim, matching the reference.
pub const OS_DOCUMENT_EXTENSIONS: [&str; 5] = ["md", "markdown", "mdx", "csv", "tsv"];

/// Whether an OS-opened document file has one of the declared associations.
#[must_use]
pub fn is_os_document(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            OS_DOCUMENT_EXTENSIONS
                .iter()
                .any(|allowed| allowed.eq_ignore_ascii_case(ext))
        })
}

/// OS "Open With" launch arguments: markdown/tabular documents only (files with other
/// extensions are ignored, like the reference OS-open filter). A folder or routed link is kept.
pub fn parse_os_open_targets(args: &[String]) -> Result<Vec<OpenTarget>, OpenError> {
    let targets = parse_open_targets(args)?;
    Ok(targets
        .into_iter()
        .filter(|target| match target {
            OpenTarget::File { path, .. } => is_os_document(path),
            OpenTarget::Workspace(_) | OpenTarget::Link(_) => true,
        })
        .collect())
}

/// A path or URL handed to the desktop app on launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenTarget {
    /// A workspace folder.
    Workspace(PathBuf),
    /// A file, optionally with a 1-based line to reveal.
    File { path: PathBuf, line: Option<usize> },
    /// A routed `lumen://` link (share, bot, connector, plugin or settings), validated.
    Link(String),
}

/// Failure parsing or resolving a launch target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenError {
    message: String,
    usage: bool,
}

impl OpenError {
    fn usage(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            usage: true,
        }
    }

    fn runtime(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            usage: false,
        }
    }

    /// Process exit code: every open failure exits `1`.
    pub const fn exit_code(&self) -> i32 {
        let _ = self.usage;
        1
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for OpenError {}

/// The held OS lock proving this process owns the desktop window.
#[derive(Debug)]
pub struct DesktopLock {
    _file: File,
}

/// Try to take the desktop instance lock without waiting. `Ok(None)` means another Lumen window
/// already holds it.
pub fn acquire_desktop_lock(data_dir: &Path) -> Result<Option<DesktopLock>, String> {
    lumen_core::fsutil::ensure_private_dir(data_dir)
        .map_err(|err| format!("io: could not create {}: {err}", data_dir.display()))?;
    let path = data_dir.join(DESKTOP_LOCK_FILE);
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&path)
        .map_err(|err| format!("io: could not open {}: {err}", path.display()))?;
    match file.try_lock() {
        Ok(()) => {
            let pid = format!("{}\n", std::process::id());
            let _ = file.set_len(0);
            let _ = file.write_all(pid.as_bytes());
            let _ = file.flush();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
            }
            Ok(Some(DesktopLock { _file: file }))
        }
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(err)) => {
            Err(format!("io: could not lock {}: {err}", path.display()))
        }
    }
}

/// Whether the arguments ask for another desktop window (`--new-window [path]`).
#[must_use]
pub fn wants_new_window(args: &[String]) -> bool {
    args.iter().any(|arg| arg == NEW_WINDOW_FLAG)
}

/// The workspace a set of targets selects: the first folder, or the workspace owning the first
/// file. `None` when no path was given.
#[must_use]
pub fn workspace_for_targets(targets: &[OpenTarget]) -> Option<PathBuf> {
    targets.iter().find_map(|target| match target {
        OpenTarget::Workspace(path) => Some(path.clone()),
        OpenTarget::File { path, .. } => Some(workspace_root_for(path)),
        OpenTarget::Link(_) => None,
    })
}

/// Arguments for the process that hosts a new window.
#[must_use]
pub fn new_window_args(workspace: Option<&Path>) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::with_capacity(2);
    args.push(OsString::from(NEW_WINDOW_FLAG));
    if let Some(workspace) = workspace {
        args.push(workspace.as_os_str().to_os_string());
    }
    args
}

/// Spawn an independent Lumen window process, optionally opening `workspace` in it. The child
/// inherits the data directory environment and runs its own event loop and `State`.
///
/// # Errors
/// The executable cannot be located or the child cannot be started.
pub fn spawn_new_window(workspace: Option<&Path>) -> Result<u32, String> {
    let exe = std::env::current_exe()
        .map_err(|err| format!("could not find the Lumen executable: {err}"))?;
    let child = Command::new(exe)
        .args(new_window_args(workspace))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("could not start a new Lumen process: {err}"))?;
    Ok(child.id())
}

/// Parse the desktop launch arguments: bare paths and `lumen://open?path=...&line=N` URLs.
/// Commands handled by the CLI never reach this parser; framework flags (including
/// `--new-window`) and their values are skipped.
pub fn parse_open_targets(args: &[String]) -> Result<Vec<OpenTarget>, OpenError> {
    let mut targets = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == NEW_WINDOW_FLAG {
            continue;
        }
        if arg.starts_with('-') {
            if matches!(
                arg.as_str(),
                "--snap" | "--script" | "--scene" | "--size" | "--scale" | "--at"
            ) || (arg == "--tree"
                && iter
                    .clone()
                    .next()
                    .is_some_and(|next| !next.starts_with('-')))
            {
                iter.next();
            }
            continue;
        }
        if let Some(link) = lumen_companion::deep_link::canonical_share_link(arg) {
            targets.push(OpenTarget::Link(link));
        } else if lumen_companion::deep_link::is_routed_link(arg) {
            if lumen_companion::deep_link::parse(arg).is_none() {
                return Err(OpenError::usage(format!("unsupported lumen link: {arg}")));
            }
            targets.push(OpenTarget::Link(arg.trim().to_owned()));
        } else if is_lumen_url(arg) {
            targets.push(parse_lumen_url(arg)?);
        } else {
            targets.push(resolve_path(Path::new(arg), None)?);
        }
    }
    Ok(targets)
}

/// Whether `text` uses the `lumen://` or `lumen:` URL scheme.
pub fn is_lumen_url(text: &str) -> bool {
    text.get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("lumen://"))
        || text
            .get(..6)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("lumen:"))
}
/// Parse `lumen://open?path=<path>[&line=<n>]`.
pub fn parse_lumen_url(text: &str) -> Result<OpenTarget, OpenError> {
    let rest = text
        .get(8..)
        .filter(|_| {
            text.get(..8)
                .is_some_and(|p| p.eq_ignore_ascii_case("lumen://"))
        })
        .or_else(|| {
            text.get(6..).filter(|_| {
                text.get(..6)
                    .is_some_and(|p| p.eq_ignore_ascii_case("lumen:"))
            })
        })
        .ok_or_else(|| OpenError::usage(format!("unsupported URL: {text}")))?;
    let (route, query) = rest.split_once('?').unwrap_or((rest, ""));
    let route = route.trim_matches('/');
    if !route.eq_ignore_ascii_case("open") {
        return Err(OpenError::usage(format!(
            "unsupported lumen URL command '{route}'; expected lumen://open?path=..."
        )));
    }
    let mut path: Option<String> = None;
    let mut line: Option<usize> = None;
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = percent_decode(raw_key)?;
        let value = percent_decode(raw_value)?;
        match key.as_str() {
            "path" => path = Some(value),
            "line" => {
                if value.is_empty() {
                    continue;
                }
                let parsed = value
                    .parse::<usize>()
                    .map_err(|_| OpenError::usage(format!("invalid line number '{value}'")))?;
                if parsed == 0 {
                    return Err(OpenError::usage("line must be 1 or greater"));
                }
                line = Some(parsed);
            }
            _ => {}
        }
    }
    let raw_path = path
        .filter(|path| !path.trim().is_empty())
        .ok_or_else(|| OpenError::usage("lumen://open requires a path parameter"))?;
    let decoded = decode_file_url(&raw_path);
    resolve_path(Path::new(&decoded), line)
}

fn decode_file_url(value: &str) -> String {
    let Some(trimmed) = value.strip_prefix("file://") else {
        return value.to_owned();
    };
    let trimmed = trimmed.strip_prefix("localhost/").unwrap_or(trimmed);
    if trimmed.as_bytes().get(1) == Some(&b':') && trimmed.starts_with('/') {
        trimmed.get(1..).unwrap_or(trimmed).to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn percent_decode(text: &str) -> Result<String, OpenError> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = bytes
                .get(index + 1..index + 3)
                .ok_or_else(|| OpenError::usage(format!("truncated percent escape in '{text}'")))?;
            let hi = hex_value(hex[0]);
            let lo = hex_value(hex[1]);
            let (Some(hi), Some(lo)) = (hi, lo) else {
                return Err(OpenError::usage(format!(
                    "invalid percent escape in '{text}'"
                )));
            };
            out.push(hi * 16 + lo);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| OpenError::usage(format!("URL is not valid UTF-8: {text}")))
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn expand_tilde(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if text == "~" || text.starts_with("~/") || text.starts_with("~\\") {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from);
        if let Some(home) = home {
            let tail = text.trim_start_matches('~').trim_start_matches(['/', '\\']);
            return if tail.is_empty() {
                home
            } else {
                home.join(tail)
            };
        }
    }
    path.to_path_buf()
}

fn resolve_path(path: &Path, line: Option<usize>) -> Result<OpenTarget, OpenError> {
    let path = expand_tilde(path);
    let absolute = if path.is_absolute() {
        path
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(&path))
            .unwrap_or(path)
    };
    let canonical = lumen_core::paths::canonicalize(&absolute).map_err(|err| {
        OpenError::runtime(format!("path not found: {}: {err}", absolute.display()))
    })?;
    if canonical.is_dir() {
        Ok(OpenTarget::Workspace(canonical))
    } else {
        Ok(OpenTarget::File {
            path: canonical,
            line,
        })
    }
}

/// Requests to enqueue for `targets`. A folder is an `OpenWorkspace`; a file switches to a
/// workspace containing it (the nearest ancestor with a project marker, else the file's folder)
/// and opens the relative path so `OpenFile` stays confined to the workspace.
pub fn open_target_requests(targets: &[OpenTarget]) -> Vec<CliRequest> {
    let mut requests = Vec::new();
    for target in targets {
        match target {
            OpenTarget::Link(url) => requests.push(CliRequest::OpenLink { url: url.clone() }),
            OpenTarget::Workspace(path) => {
                requests.push(CliRequest::OpenWorkspace {
                    path: path.to_string_lossy().into_owned(),
                });
            }
            OpenTarget::File { path, line } => {
                let root = workspace_root_for(path);
                if let Ok(relative) = path.strip_prefix(&root) {
                    requests.push(CliRequest::OpenWorkspace {
                        path: root.to_string_lossy().into_owned(),
                    });
                    let mut rel = relative.to_string_lossy().replace('\\', "/");
                    if let Some(line) = line {
                        rel.push_str(&format!("#L{line}"));
                    }
                    requests.push(CliRequest::OpenFile { path: rel });
                } else {
                    requests.push(CliRequest::OpenWorkspace {
                        path: path.to_string_lossy().into_owned(),
                    });
                }
            }
        }
    }
    requests
}

/// Workspace root for an opened file: the nearest ancestor with `.git`, `.lumen`, or
/// `Cargo.toml`, else the file's parent directory.
fn workspace_root_for(file: &Path) -> PathBuf {
    let parent = file.parent().unwrap_or(file);
    let mut cursor = Some(parent);
    while let Some(dir) = cursor {
        if dir.join(".git").exists()
            || dir.join(".lumen").exists()
            || dir.join("Cargo.toml").is_file()
        {
            return dir.to_path_buf();
        }
        cursor = dir.parent();
    }
    parent.to_path_buf()
}

/// Queue every request for `targets` in the desktop data directory.
pub fn queue_open_targets(data_dir: &Path, targets: &[OpenTarget]) -> Result<usize, String> {
    let requests = open_target_requests(targets);
    let count = requests.len();
    for request in requests {
        cli_queue::enqueue(data_dir, request)?;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routed_links_become_link_targets_and_queue_requests() {
        let args = vec!["lumen://bot/b-1?botItem=3".to_owned()];
        let targets = parse_open_targets(&args).expect("targets");
        assert_eq!(
            targets,
            vec![OpenTarget::Link("lumen://bot/b-1?botItem=3".to_owned())]
        );
        assert_eq!(workspace_for_targets(&targets), None);
        assert_eq!(
            open_target_requests(&targets),
            vec![CliRequest::OpenLink {
                url: "lumen://bot/b-1?botItem=3".to_owned()
            }]
        );
        for bad in [
            "lumen://bot/../x",
            "lumen://bogus/route",
            "lumen://skills/share/a b",
        ] {
            assert!(parse_open_targets(&[bad.to_owned()]).is_err(), "{bad}");
        }
    }

    fn temp_dir(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "lumen-open-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create temp dir");
        path
    }

    fn url(path: &str, line: Option<usize>) -> String {
        let encoded = path.replace(' ', "%20");
        match line {
            Some(line) => format!("lumen://open?path={encoded}&line={line}"),
            None => format!("lumen://open?path={encoded}"),
        }
    }

    #[test]
    fn paths_and_urls_parse_into_workspace_and_file_targets() {
        let dir = temp_dir("parse");
        let folder = dir.join("work tree");
        std::fs::create_dir_all(&folder).expect("folder");
        let file = folder.join("main.rs");
        std::fs::write(&file, "fn main() {}\n").expect("file");

        let targets = parse_open_targets(&[
            folder.to_string_lossy().into_owned(),
            url(&file.to_string_lossy(), Some(7)),
        ])
        .expect("targets");
        let canonical_folder = lumen_core::paths::canonicalize(&folder).expect("canonical folder");
        let canonical_file = lumen_core::paths::canonicalize(&file).expect("canonical file");
        assert_eq!(
            targets,
            vec![
                OpenTarget::Workspace(canonical_folder),
                OpenTarget::File {
                    path: canonical_file.clone(),
                    line: Some(7)
                }
            ]
        );

        let parsed = parse_lumen_url(&url(&file.to_string_lossy(), Some(12))).expect("url");
        assert_eq!(
            parsed,
            OpenTarget::File {
                path: canonical_file,
                line: Some(12)
            }
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_urls_and_missing_paths_report_exit_codes() {
        for bad in [
            "lumen://other?path=/tmp",
            "lumen://open",
            "lumen://open?path=%zz",
            "lumen://open?path=/tmp&line=0",
            "lumen://open?path=/tmp&line=abc",
        ] {
            let err = parse_lumen_url(bad).expect_err(bad);
            assert_eq!(err.exit_code(), 1, "{bad}: {err}");
        }
        let missing = temp_dir("missing").join("nope");
        let err = parse_open_targets(&[missing.to_string_lossy().into_owned()])
            .expect_err("missing path");
        assert_eq!(err.exit_code(), 1);
        assert!(err.to_string().contains("path not found"), "{err}");
    }

    #[test]
    fn file_target_queues_workspace_and_relative_file_with_line() {
        let root = temp_dir("root");
        std::fs::create_dir_all(root.join(".git")).expect("marker");
        std::fs::create_dir_all(root.join("src/nested")).expect("nested");
        let file = root.join("src/nested/main.rs");
        std::fs::write(&file, "fn main() {}\n").expect("file");
        let canonical_root = lumen_core::paths::canonicalize(&root).expect("canonical root");
        let canonical_file = lumen_core::paths::canonicalize(&file).expect("canonical file");
        let requests = open_target_requests(&[
            OpenTarget::Workspace(canonical_root.clone()),
            OpenTarget::File {
                path: canonical_file.clone(),
                line: Some(9),
            },
        ]);
        assert_eq!(requests.len(), 3);
        assert_eq!(
            requests[0],
            CliRequest::OpenWorkspace {
                path: canonical_root.to_string_lossy().into_owned()
            }
        );
        assert_eq!(
            requests[1],
            CliRequest::OpenWorkspace {
                path: canonical_root.to_string_lossy().into_owned()
            }
        );
        assert_eq!(
            requests[2],
            CliRequest::OpenFile {
                path: "src/nested/main.rs#L9".into()
            }
        );

        let data = temp_dir("data");
        let queued = queue_open_targets(
            &data,
            &[OpenTarget::File {
                path: canonical_file,
                line: Some(3),
            }],
        )
        .expect("queue");
        assert_eq!(queued, 2);
        let taken = cli_queue::take_all(&data);
        assert_eq!(taken.len(), 2);
        assert!(matches!(taken[0], CliRequest::OpenWorkspace { .. }));
        assert!(matches!(&taken[1], CliRequest::OpenFile { path } if path.ends_with("#L3")));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn desktop_lock_is_exclusive_and_released_on_drop() {
        let dir = temp_dir("lock");
        let first = acquire_desktop_lock(&dir)
            .expect("lock")
            .expect("first holder");
        assert!(
            acquire_desktop_lock(&dir).expect("probe").is_none(),
            "second holder must be refused"
        );
        drop(first);
        assert!(
            acquire_desktop_lock(&dir).expect("again").is_some(),
            "lock must be free after drop"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod os_document_tests {
    use super::*;

    #[test]
    fn os_open_targets_keep_only_declared_document_associations() {
        for allowed in [
            "notes.md",
            "README.markdown",
            "Doc.mdx",
            "data.csv",
            "table.TSV",
        ] {
            assert!(is_os_document(Path::new(allowed)), "{allowed}");
        }
        for denied in ["main.rs", "photo.png", "Makefile", "notes.md.bak"] {
            assert!(!is_os_document(Path::new(denied)), "{denied}");
        }
        let dir = lumen_core::testutil::short_temp_dir();
        let md = dir.join("note.md");
        let rs = dir.join("main.rs");
        std::fs::write(&md, "# hi\n").expect("md");
        std::fs::write(&rs, "fn main() {}\n").expect("rs");
        let targets = parse_os_open_targets(&[
            md.to_string_lossy().into_owned(),
            rs.to_string_lossy().into_owned(),
        ])
        .expect("targets");
        assert_eq!(targets.len(), 1);
        assert!(matches!(&targets[0], OpenTarget::File { path, .. } if path.ends_with("note.md")));
    }
}
