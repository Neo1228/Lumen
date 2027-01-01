//! Text that was cut from a request, kept so the model can read it back with
//! `read_file shake:{id}`.
//!
//! The id is the content address of the text, so the same text is stored once and a request that
//! names it is the same bytes every time. Nothing is written until the host names a folder with
//! [`set_root`]; without one a cut is made with no way back and says nothing about one.
//!
//! [`put`] and [`collect_garbage`] touch the disk: call them off the UI thread.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// What a path to a stored text starts with.
pub const SCHEME: &str = "shake:";
/// Hex digits of an id.
const ID_CHARS: usize = 32;

#[cfg(not(test))]
static ROOT: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);

// Tests run side by side in one process: each test thread keeps its own folder. A thread that
// set none, a turn's worker in a dependent crate's tests, reads the shared one.
#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static OWN_ROOT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Keep stored texts in `dir` from now on. Does no I/O.
pub fn set_root(dir: &Path) {
    #[cfg(not(test))]
    if let Ok(mut root) = ROOT.write() {
        *root = Some(dir.to_path_buf());
    }
    #[cfg(any(test, feature = "test-support"))]
    OWN_ROOT.set(Some(dir.to_path_buf()));
}

fn root() -> Option<PathBuf> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(own) = OWN_ROOT.with_borrow(Clone::clone) {
        return Some(own);
    }
    #[cfg(not(test))]
    return ROOT.read().ok()?.clone();
    #[cfg(test)]
    return None;
}

/// `work`, to run on another thread with the folder this thread keeps stored texts in.
pub fn carrying<T>(work: impl FnOnce() -> T) -> impl FnOnce() -> T {
    let dir = root();
    move || {
        if let Some(dir) = dir {
            set_root(&dir);
        }
        work()
    }
}

/// The content address of `text`.
#[must_use]
pub fn id_of(text: &str) -> String {
    let mut id = lumen_common::hash::sha256_hex(text.as_bytes());
    id.truncate(ID_CHARS);
    id
}

fn file_of(root: &Path, id: &str) -> PathBuf {
    root.join(format!("{id}.txt"))
}

/// Store `text` and return its id, or `None` when there is no folder or it cannot be written.
pub fn put(text: &str) -> Option<String> {
    let root = root()?;
    let id = id_of(text);
    let path = file_of(&root, &id);
    // A file of another length is what a crash or a full disk left: it is written again.
    if fs::metadata(&path).is_ok_and(|meta| meta.is_file() && meta.len() == text.len() as u64) {
        // Still in use: keep it away from the next collection.
        if let Ok(file) = fs::File::options().write(true).open(&path) {
            let _ = file.set_modified(SystemTime::now());
        }
        return Some(id);
    }
    lumen_core::fsutil::ensure_private_dir(&root).ok()?;
    lumen_core::fsutil::write_private(&path, text).ok()?;
    Some(id)
}

/// The file behind `shake:{id}`. Anything that is not exactly that, or names nothing stored,
/// resolves to nothing.
#[must_use]
pub fn resolve(path: &str) -> Option<PathBuf> {
    let id = path.strip_prefix(SCHEME)?;
    if id.len() != ID_CHARS || !id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let file = file_of(&root()?, id);
    fs::symlink_metadata(&file)
        .ok()?
        .file_type()
        .is_file()
        .then_some(file)
}

/// Delete the stored text `id`. `false` when there is no folder, the id is not one, or nothing
/// was deleted.
pub fn remove(id: &str) -> bool {
    resolve(&format!("{SCHEME}{id}")).is_some_and(|file| fs::remove_file(file).is_ok())
}

/// Delete stored texts not written or asked for in `max_age`. Returns how many went.
pub fn collect_garbage(max_age: Duration) -> usize {
    let Some(entries) = root().and_then(|root| fs::read_dir(root).ok()) else {
        return 0;
    };
    let now = SystemTime::now();
    entries
        .flatten()
        .filter(|entry| {
            let path = entry.path();
            let ours = path
                .extension()
                .and_then(|extension| extension.to_str())
                // `tmp-<pid>-<n>` is what an interrupted atomic write leaves.
                .is_some_and(|extension| extension == "txt" || extension.starts_with("tmp"));
            let old = entry
                .metadata()
                .ok()
                .filter(fs::Metadata::is_file)
                .and_then(|meta| meta.modified().ok())
                .and_then(|modified| now.duration_since(modified).ok())
                .is_some_and(|age| age > max_age);
            ours && old && fs::remove_file(path).is_ok()
        })
        .count()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed unwrap is a failed test")]
mod tests {
    use super::*;

    #[test]
    fn stored_text_is_private_resolves_only_by_exact_id_and_is_collected() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-spill", "store");
        let root = dir.join("shake");
        set_root(&root);
        let id = put("the whole output").unwrap();
        assert_eq!(id.len(), ID_CHARS);
        assert_eq!(put("the whole output").as_deref(), Some(id.as_str()));
        let file = resolve(&format!("shake:{id}")).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "the whole output");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        fs::write(dir.join("secret.txt"), "no").unwrap();
        for bad in [
            "shake:../secret",
            "shake:..%2Fsecret",
            "shake:",
            "shake:0123456789abcdef0123456789abcde",
            "shake:0123456789ABCDEF0123456789ABCDEF",
            "shake:0123456789abcdef0123456789abcdef/x",
            "shake:00000000000000000000000000000000",
            id.as_str(),
        ] {
            assert!(resolve(bad).is_none(), "{bad}");
        }
        // What a crash left of a text is written again.
        fs::write(&file, "the wh").unwrap();
        assert_eq!(put("the whole output").as_deref(), Some(id.as_str()));
        assert_eq!(fs::read_to_string(&file).unwrap(), "the whole output");
        let gone = put("removed at once").unwrap();
        assert!(!remove("../secret"));
        assert!(remove(&gone));
        assert!(resolve(&format!("shake:{gone}")).is_none());
        assert!(!remove(&gone));
        assert_eq!(collect_garbage(Duration::from_secs(3_600)), 0);
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(8 * 24 * 3_600))
            .unwrap();
        assert_eq!(collect_garbage(Duration::from_secs(7 * 24 * 3_600)), 1);
        assert!(resolve(&format!("shake:{id}")).is_none());
    }
}
