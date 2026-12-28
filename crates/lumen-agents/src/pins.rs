//! Pins of the agent executables Lumen starts.
//!
//! The first start of an executable records its SHA-256 (trust on first use). A later start whose
//! file differs is held until a person allows it, with the path and the old and new versions and
//! hashes. Agent CLIs update themselves, so a change is often expected; the point is that it is
//! never silent.
//!
//! Only the launched file is hashed (after following links), not the libraries or packages it
//! loads, and nothing is run to learn a version: it is read from the install path or the nearest
//! `package.json`.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The pin file in the data directory.
pub const PIN_FILE: &str = "agent_binaries.json";
const MAX_STORE_BYTES: u64 = 512 * 1024;
/// Executables larger than this are not agent CLIs.
const MAX_BINARY_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// What an executable was when it was allowed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binary {
    pub sha256: String,
    /// From the install path or `package.json`; `None` when neither says.
    #[serde(default)]
    pub version: Option<String>,
    /// The file the path led to.
    pub resolved: PathBuf,
}

/// An allowed executable that is now something else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The path Lumen starts.
    pub path: PathBuf,
    pub old: Binary,
    pub new: Binary,
}

impl Change {
    /// Whether the version moved with the file, as an update does.
    #[must_use]
    pub fn looks_like_update(&self) -> bool {
        matches!((&self.old.version, &self.new.version), (Some(old), Some(new)) if old != new)
    }

    /// Path, versions and hashes, one per line.
    #[must_use]
    pub fn describe(&self) -> String {
        let version = |binary: &Binary| binary.version.clone().unwrap_or_else(|| "?".to_owned());
        format!(
            "path: {}\nversion: {} -> {}\nsha256 before: {}\nsha256 now: {}",
            shown(&self.path),
            version(&self.old),
            version(&self.new),
            self.old.sha256,
            self.new.sha256
        )
    }
}

/// A path as text that cannot move the cursor or reorder what is around it.
fn shown(path: &Path) -> String {
    path.to_string_lossy()
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
                '?'
            } else {
                c
            }
        })
        .collect()
}

/// The outcome of [`check`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    /// First start of this path: recorded now.
    Pinned,
    Unchanged,
    Changed(Box<Change>),
}

/// Compare `program` (an absolute path) with what was allowed, recording it on first sight.
///
/// # Errors
/// The executable or the pin file cannot be read, or the pin cannot be written. Callers must not
/// start the program then.
pub fn check(data_dir: &Path, program: &Path) -> Result<Check, String> {
    let current = inspect(program)?;
    let _held = STORE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut pins = load(data_dir)?;
    let key = program.to_string_lossy().into_owned();
    match pins.get(&key) {
        None => {
            pins.insert(key, current);
            save(data_dir, &pins)?;
            Ok(Check::Pinned)
        }
        Some(old) if old.sha256 == current.sha256 => Ok(Check::Unchanged),
        Some(old) => Ok(Check::Changed(Box::new(Change {
            path: program.to_path_buf(),
            old: old.clone(),
            new: current,
        }))),
    }
}

/// Record that a person allowed `change`. The allowed bytes are the ones they were shown: if the
/// file changed again since, the next [`check`] asks again.
///
/// # Errors
/// The pin file cannot be read or written.
pub fn approve(data_dir: &Path, change: &Change) -> Result<(), String> {
    let _held = STORE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut pins = load(data_dir)?;
    pins.insert(
        change.path.to_string_lossy().into_owned(),
        change.new.clone(),
    );
    save(data_dir, &pins)
}

/// Hash `program` ahead of a start, so that [`check`] is quick on the thread that needs it.
pub fn warm(program: &Path) {
    let _ = inspect(program);
}

static STORE: Mutex<()> = Mutex::new(());

fn load(data_dir: &Path) -> Result<BTreeMap<String, Binary>, String> {
    let path = data_dir.join(PIN_FILE);
    let unreadable = |why: String| {
        format!(
            "{} cannot be read ({why}); delete it to record the agents again",
            path.display()
        )
    };
    match std::fs::metadata(&path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(err) => Err(unreadable(err.to_string())),
        Ok(meta) if meta.len() > MAX_STORE_BYTES => Err(unreadable("too large".to_owned())),
        Ok(_) => {
            let text = std::fs::read_to_string(&path).map_err(|err| unreadable(err.to_string()))?;
            serde_json::from_str(&text).map_err(|err| unreadable(err.to_string()))
        }
    }
}

fn save(data_dir: &Path, pins: &BTreeMap<String, Binary>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(pins).map_err(|err| err.to_string())?;
    std::fs::create_dir_all(data_dir)
        .and_then(|()| lumen_core::fsutil::write_atomic(&data_dir.join(PIN_FILE), text.as_bytes()))
        .map_err(|err| format!("could not record the agent executable: {err}"))
}

/// What tells a file apart without reading it. `changed` is the inode change time, which a user
/// process cannot set.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
    inode: u64,
    changed: (i64, i64),
}

#[cfg(unix)]
fn stamp(meta: &std::fs::Metadata) -> Option<Stamp> {
    use std::os::unix::fs::MetadataExt;
    Some(Stamp {
        len: meta.len(),
        modified: meta.modified().ok(),
        inode: meta.ino(),
        changed: (meta.ctime(), meta.ctime_nsec()),
    })
}

/// Without a change time a kept modification time could hide a swap: hash every time.
#[cfg(not(unix))]
fn stamp(_meta: &std::fs::Metadata) -> Option<Stamp> {
    None
}

static DIGESTS: Mutex<BTreeMap<PathBuf, (Stamp, String)>> = Mutex::new(BTreeMap::new());

fn digest(resolved: &Path) -> Result<String, String> {
    let fail = |why: String| format!("could not read {}: {why}", shown(resolved));
    let meta = std::fs::metadata(resolved).map_err(|err| fail(err.to_string()))?;
    if !meta.is_file() || meta.len() > MAX_BINARY_BYTES {
        return Err(fail("not a program file".to_owned()));
    }
    let now = stamp(&meta);
    if let Some(now) = now
        && let Some((then, hash)) = DIGESTS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(resolved)
        && *then == now
    {
        return Ok(hash.clone());
    }
    let mut file = std::fs::File::open(resolved).map_err(|err| fail(err.to_string()))?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut chunk).map_err(|err| fail(err.to_string()))?;
        if read == 0 {
            break;
        }
        hasher.update(&chunk[..read]);
    }
    let hash: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if let Some(now) = now {
        DIGESTS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(resolved.to_path_buf(), (now, hash.clone()));
    }
    Ok(hash)
}

fn inspect(program: &Path) -> Result<Binary, String> {
    let resolved = std::fs::canonicalize(program)
        .map_err(|err| format!("could not find {}: {err}", shown(program)))?;
    Ok(Binary {
        sha256: digest(&resolved)?,
        version: version_of(&resolved),
        resolved,
    })
}

/// `2.1.0` out of `…/versions/2.1.0/…`, or the `version` of the package the file belongs to.
fn version_of(resolved: &Path) -> Option<String> {
    let numbered = |part: &str| {
        let part = part.strip_prefix('v').unwrap_or(part);
        part.split('.').count() >= 3
            && part.starts_with(|c: char| c.is_ascii_digit())
            && part.len() <= 40
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
    };
    if let Some(found) = resolved
        .components()
        .rev()
        .filter_map(|part| part.as_os_str().to_str())
        .find(|part| numbered(part))
    {
        return Some(found.to_owned());
    }
    resolved.ancestors().skip(1).take(4).find_map(|folder| {
        let path = folder.join("package.json");
        let meta = std::fs::metadata(&path).ok()?;
        if meta.len() > MAX_STORE_BYTES {
            return None;
        }
        let package: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
        let version = package.get("version")?.as_str()?;
        numbered(version).then(|| version.to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_core::testutil::TestDir;

    #[test]
    fn a_changed_executable_is_reported_until_allowed() {
        let dir = TestDir::with_prefix("lumen-agent-pins", "change");
        let program = dir.join("agent");
        std::fs::write(&program, "one").expect("write");
        assert_eq!(check(&dir, &program), Ok(Check::Pinned));
        assert_eq!(check(&dir, &program), Ok(Check::Unchanged));
        std::fs::write(&program, "two!").expect("rewrite");
        let Ok(Check::Changed(change)) = check(&dir, &program) else {
            panic!("the change must be reported");
        };
        assert_ne!(change.old.sha256, change.new.sha256);
        let text = change.describe();
        assert!(text.contains(&change.old.sha256) && text.contains(&change.new.sha256));
        assert!(!change.looks_like_update());
        // Not allowed yet: asked again.
        assert!(matches!(check(&dir, &program), Ok(Check::Changed(_))));
        approve(&dir, &change).expect("approve");
        assert_eq!(check(&dir, &program), Ok(Check::Unchanged));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn an_update_behind_a_link_shows_both_versions() {
        let dir = TestDir::with_prefix("lumen-agent-pins", "update");
        for version in ["1.0.0", "1.1.0"] {
            let folder = dir.join("versions").join(version);
            std::fs::create_dir_all(&folder).expect("folder");
            std::fs::write(folder.join("agent"), version).expect("write");
        }
        let link = dir.join("agent");
        std::os::unix::fs::symlink(dir.join("versions/1.0.0/agent"), &link).expect("link");
        assert_eq!(check(&dir, &link), Ok(Check::Pinned));
        std::fs::remove_file(&link).expect("unlink");
        std::os::unix::fs::symlink(dir.join("versions/1.1.0/agent"), &link).expect("relink");
        let Ok(Check::Changed(change)) = check(&dir, &link) else {
            panic!("the update must be reported");
        };
        assert!(change.looks_like_update());
        assert!(change.describe().contains("version: 1.0.0 -> 1.1.0"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unreadable_pin_file_stops_the_start() {
        let dir = TestDir::with_prefix("lumen-agent-pins", "corrupt");
        let program = dir.join("agent");
        std::fs::write(&program, "one").expect("write");
        std::fs::write(dir.join(PIN_FILE), "{").expect("corrupt");
        assert!(check(&dir, &program).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
