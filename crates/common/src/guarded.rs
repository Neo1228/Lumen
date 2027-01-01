//! Files that decide what an agent may do (the approval ledger, trust and gate records). While a
//! tool call runs, Lumen keeps the content it knows of each: what was there before the call, and
//! then what Lumen itself wrote. Anything else on disk is a change it did not make. A write of
//! Lumen that builds on such a change does not make it Lumen's own.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use sha2::{Digest, Sha256};

/// Largest guarded file that is compared and restored.
const MAX_BYTES: u64 = 16 * 1024 * 1024;

/// What is at a path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Content {
    /// Where the path points when it is a symlink.
    pub link: Option<PathBuf>,
    /// `None` without a readable file.
    pub bytes: Option<Vec<u8>>,
}

impl Content {
    /// Read what is at `path` now.
    #[must_use]
    pub fn of(path: &Path) -> Self {
        let bytes = std::fs::metadata(path)
            .ok()
            .filter(|meta| meta.is_file() && meta.len() <= MAX_BYTES)
            .and_then(|_| std::fs::read(path).ok());
        Self {
            link: std::fs::read_link(path).ok(),
            bytes,
        }
    }
}

/// What one watch knows of its file.
struct Known {
    key: PathBuf,
    content: Content,
    /// What Lumen is writing at this moment.
    pending: Option<Vec<u8>>,
}

type Hash = Option<[u8; 32]>;

#[derive(Default)]
struct Registry {
    /// Per file, how often Lumen wrote it and what it wrote last.
    written: HashMap<PathBuf, (u64, Hash)>,
    watched: HashMap<u64, Known>,
    next: u64,
}

impl Registry {
    fn of<'a>(&'a mut self, key: &'a Path) -> impl Iterator<Item = &'a mut Known> {
        self.watched
            .values_mut()
            .filter(move |known| known.key == key)
    }

    fn count(&mut self, key: &Path, bytes: Option<&[u8]>) {
        let entry = self.written.entry(key.to_path_buf()).or_default();
        *entry = (entry.0 + 1, hash(bytes));
    }
}

static REGISTRY: LazyLock<Mutex<Registry>> = LazyLock::new(Mutex::default);

fn registry() -> MutexGuard<'static, Registry> {
    REGISTRY.lock().unwrap_or_else(PoisonError::into_inner)
}

fn hash(bytes: Option<&[u8]>) -> Hash {
    bytes.map(|bytes| Sha256::digest(bytes).into())
}

/// One spelling per file, whether or not it exists yet.
fn key(path: &Path) -> PathBuf {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => crate::paths::canonicalize(parent)
            .unwrap_or_else(|_| parent.to_path_buf())
            .join(name),
        _ => path.to_path_buf(),
    }
}

/// A file looked after until this is dropped.
#[derive(Debug)]
pub struct Watched {
    id: u64,
    path: PathBuf,
}

impl Watched {
    /// Watch `path` from what is there now.
    #[must_use]
    pub fn new(path: &Path) -> Self {
        Self::from(path, Content::of(path))
    }

    /// Watch `path` from what was there earlier.
    #[must_use]
    pub fn from(path: &Path, content: Content) -> Self {
        let key = key(path);
        let mut registry = registry();
        registry.next += 1;
        let id = registry.next;
        let known = Known {
            key,
            content,
            pending: None,
        };
        registry.watched.insert(id, known);
        Self {
            id,
            path: path.to_path_buf(),
        }
    }

    /// The last content that is nobody else's change.
    #[must_use]
    pub fn known(&self) -> Content {
        let registry = registry();
        let known = registry.watched.get(&self.id);
        known.map(|known| known.content.clone()).unwrap_or_default()
    }

    /// What is there now, when Lumen neither found nor wrote it.
    #[must_use]
    pub fn changed(&self) -> Option<Content> {
        let registry = registry();
        let known = registry.watched.get(&self.id)?;
        let now = Content::of(&self.path);
        let own = now == known.content || known.pending.is_some() && now.bytes == known.pending;
        (!own).then_some(now)
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        registry().watched.remove(&self.id);
    }
}

/// Whether `bytes`, as read from `path`, are what every running watch knows of it. A store asks
/// this about the bytes it is about to build on.
#[must_use]
pub fn agrees(path: &Path, bytes: Option<&[u8]>) -> bool {
    let key = key(path);
    registry()
        .of(&key)
        .all(|known| known.content.bytes.as_deref() == bytes)
}

/// Replace `path` by `after` as Lumen itself; `write` does it. `sound` says that `after` holds
/// nothing but what a person chose or [`agrees`] confirmed. Otherwise the watches keep what they
/// knew, and find the change that `after` was built on.
///
/// # Errors
/// Those of `write`.
pub fn write<T, E>(
    path: &Path,
    after: &[u8],
    sound: bool,
    write: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    let key = key(path);
    {
        let mut registry = registry();
        registry.count(&key, Some(after));
        if sound {
            registry
                .of(&key)
                .for_each(|known| known.pending = Some(after.to_vec()));
        }
    }
    let written = write();
    let mut registry = registry();
    for known in registry.of(&key) {
        known.pending = None;
        if sound && written.is_ok() {
            known.content = Content {
                link: std::fs::read_link(path).ok(),
                bytes: Some(after.to_vec()),
            };
        }
    }
    written
}

/// Take `content` of `path` as known: a person allowed it, or it was put back.
pub fn accept(path: &Path, content: &Content) {
    let key = key(path);
    let mut registry = registry();
    registry.count(&key, content.bytes.as_deref());
    for known in registry.of(&key) {
        known.content = content.clone();
        known.pending = None;
    }
}

/// Record that Lumen is about to replace or remove the folder `path`, or has put it back. Only
/// [`generation`] tells: what is in a folder is not known here.
pub fn replaced(path: &Path) {
    registry().count(&key(path), None);
}

/// How many times Lumen replaced `path` in this process, or took its content as known.
#[must_use]
pub fn generation(path: &Path) -> u64 {
    let registry = registry();
    registry.written.get(&key(path)).map_or(0, |entry| entry.0)
}

/// Whether what is at `path` is what Lumen last wrote or took as known there.
#[must_use]
pub fn is_own(path: &Path) -> bool {
    let last = registry().written.get(&key(path)).map(|entry| entry.1);
    last == Some(hash(Content::of(path).bytes.as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TestDir;

    fn put(path: &Path, text: &str) {
        std::fs::write(path, text).expect("write");
    }

    fn own(path: &Path, text: &str, sound: bool) {
        write(path, text.as_bytes(), sound, || std::fs::write(path, text)).expect("write");
    }

    #[test]
    fn a_write_of_lumen_hides_no_other_change() {
        let dir = TestDir::new("guarded");
        let path = dir.join("rules.json");
        put(&path, "a");
        let watched = Watched::new(&path);
        assert_eq!(watched.changed(), None);
        own(&path, "ab", agrees(&path, Some(b"a")));
        assert_eq!(watched.changed(), None, "Lumen wrote it");
        // Later than the write.
        put(&path, "ab, planted");
        assert!(!is_own(&path));
        assert!(watched.changed().is_some());
        // Below the next one.
        let sound = agrees(&path, Some(b"ab, planted"));
        assert!(!sound);
        own(&path, "ab, planted, c", sound);
        assert!(is_own(&path));
        assert!(watched.changed().is_some());
        assert_eq!(watched.known().bytes.as_deref(), Some(&b"ab"[..]));
        // An older state is a change too: it may bring back what was withdrawn.
        put(&path, "a");
        assert!(watched.changed().is_some());
        accept(&path, &Content::of(&path));
        assert_eq!(watched.changed(), None);
    }

    #[test]
    fn a_failed_write_changes_nothing() {
        let dir = TestDir::new("guarded-failed");
        let path = dir.join("rules.json");
        put(&path, "a");
        let watched = Watched::new(&path);
        let failed: Result<(), ()> = write(&path, b"b", true, || {
            assert_eq!(watched.changed(), None);
            put(&path, "b");
            assert_eq!(watched.changed(), None, "it is being written");
            put(&path, "a");
            Err(())
        });
        assert!(failed.is_err());
        assert_eq!(watched.changed(), None);
        put(&path, "b");
        assert!(watched.changed().is_some());
    }
}
