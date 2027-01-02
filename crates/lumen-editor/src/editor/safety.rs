//! The old bytes of a file while it is rewritten in place, kept in Lumen's private folder, never
//! in the project. Each save has a folder of its own there, locked for as long as it runs: one
//! whose lock can be taken was interrupted.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use super::{decode, hash_bytes};

const OLD: &str = "save.old";
const META: &str = "save.meta";

static ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Keep the safety copies of this process below `dir`. The first call wins; without one they go
/// to a private folder under the system's temporary directory.
pub fn set_safety_root(dir: PathBuf) {
    let _ = ROOT.set(dir);
}

/// Which buffer a save belongs to.
#[derive(Debug, Clone)]
#[cfg_attr(
    not(unix),
    allow(dead_code, reason = "Windows saves by rename and needs no safety copy")
)]
pub(super) struct Kept {
    /// The workspace the path is relative to.
    pub(super) root: PathBuf,
    pub(super) path: String,
}

#[derive(Serialize, Deserialize)]
struct Meta {
    root: PathBuf,
    path: String,
    target: PathBuf,
    new_hash: String,
    old_hash: String,
}

/// A safety copy of a running save.
#[cfg(unix)]
pub(super) struct Copy {
    dir: PathBuf,
    lock: std::fs::File,
}

#[cfg(unix)]
impl Copy {
    pub(super) fn path(&self) -> PathBuf {
        self.dir.join(OLD)
    }

    /// The new bytes are on disk.
    pub(super) fn remove(self) {
        let _ = std::fs::remove_dir_all(&self.dir);
        drop(self.lock);
        // Without a data folder the copies go to a temporary one, which is not left behind empty.
        if ROOT.get().is_none()
            && let Some(top) = self.dir.parent()
        {
            let _ = std::fs::remove_dir(top);
        }
    }
}

/// Put `old` aside before `target` of `kept` is rewritten with `new`.
#[cfg(unix)]
pub(super) fn keep(kept: &Kept, old: &[u8], new: &[u8]) -> std::io::Result<Copy> {
    use std::sync::atomic::{AtomicU64, Ordering};

    use lumen_core::fsutil::write_private;

    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let top = ROOT
        .get()
        .cloned()
        .unwrap_or_else(|| std::env::temp_dir().join("lumen-unsaved"));
    let dir = new_folder(
        &top,
        &format!(
            "save-{}-{}-{}",
            std::process::id(),
            lumen_core::timeutil::now_secs(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ),
    )?;
    let lock = lumen_common::fslock::lock_file(&dir.join(".lock"), std::time::Duration::ZERO)?;
    let target = kept.root.join(&kept.path);
    let meta = Meta {
        root: kept.root.clone(),
        path: kept.path.clone(),
        target,
        new_hash: hash_bytes(new),
        old_hash: hash_bytes(old),
    };
    write_private(&dir.join(OLD), old)?;
    // Written last: a folder without it never got as far as the file.
    write_private(&dir.join(META), serde_json::to_vec(&meta)?)?;
    Ok(Copy { dir, lock })
}

/// The private folder `name` below `top`. A save of another process takes an empty temporary
/// `top` away as it ends; making a folder inside one that is going fails (macOS calls it an
/// invalid argument, or finds it there and then gone), so it is tried again.
#[cfg(unix)]
fn new_folder(top: &Path, name: &str) -> std::io::Result<PathBuf> {
    use std::io::ErrorKind;

    use lumen_core::fsutil::ensure_private_dir;

    let dir = top.join(name);
    let mut tries = 0;
    loop {
        match ensure_private_dir(top).and_then(|()| ensure_private_dir(&dir)) {
            Err(err)
                if tries < 100
                    && matches!(
                        err.kind(),
                        ErrorKind::NotFound | ErrorKind::InvalidInput | ErrorKind::AlreadyExists
                    ) =>
            {
                tries += 1;
                std::thread::yield_now();
            }
            made => return made.map(|()| dir),
        }
    }
}

/// A file a save left half written, and the text it had before.
#[derive(Debug)]
pub struct Interrupted {
    pub root: PathBuf,
    pub path: String,
    pub old_text: String,
    /// Hash of what the file holds now.
    pub disk_hash: String,
}

/// What the dead save folder `dir` still owes: `None` when it is not a save folder or has to be
/// kept (its old bytes are no text), `Some(None)` when the file is whole, else the old text.
#[must_use]
pub fn interrupted_save(dir: &Path) -> Option<Option<Interrupted>> {
    let name = dir.file_name()?.to_string_lossy();
    if !name.starts_with("save-") {
        return None;
    }
    let meta = match std::fs::read(dir.join(META)) {
        Ok(meta) => meta,
        // The save never got as far as the file.
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Some(None),
        Err(_) => return None,
    };
    let meta: Meta = serde_json::from_slice(&meta).ok()?;
    // lossy-read: a file that is gone or out of reach differs from both texts, so the old is offered.
    let disk_hash = std::fs::read(&meta.target)
        .map(|bytes| hash_bytes(&bytes))
        .unwrap_or_default();
    if disk_hash == meta.new_hash || disk_hash == meta.old_hash {
        return Some(None);
    }
    let old = std::fs::read(dir.join(OLD)).ok()?;
    Some(Some(Interrupted {
        root: meta.root,
        path: meta.path,
        old_text: decode(&old).ok()?.text,
        disk_hash,
    }))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// Without a data folder every process keeps its copies below one temporary folder, and the
    /// last save to end takes that folder away while another is about to use it.
    #[test]
    fn a_folder_is_made_while_other_saves_take_the_shared_one_away() {
        let dir = lumen_common::testutil::TestDir::new("safety-shared");
        let top = dir.join("shared");
        let savers: Vec<_> = (0..8)
            .map(|saver| {
                let top = top.clone();
                std::thread::spawn(move || {
                    (0..4000).find_map(|save| {
                        match new_folder(&top, &format!("save-{saver}-{save}")) {
                            Ok(made) => {
                                let _ = std::fs::remove_dir(made);
                                let _ = std::fs::remove_dir(&top);
                                None
                            }
                            Err(err) => Some(err.to_string()),
                        }
                    })
                })
            })
            .collect();
        for saver in savers {
            assert_eq!(saver.join().ok().flatten(), None);
        }
    }
}
