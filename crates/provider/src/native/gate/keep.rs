//! What a refusal takes away is kept beside, as far as there is room; the rest is counted, so that
//! nobody's files disappear without a word.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::state::{MAX_GUARDED_BYTES, State};
use super::watch::list;
use crate::native::user_input::Vault;

/// How much one refusal may keep; an agent can add any amount.
pub(super) struct Room {
    files: usize,
    bytes: u64,
}

impl Default for Room {
    fn default() -> Self {
        Self {
            files: 1_000,
            bytes: 256 * 1024 * 1024,
        }
    }
}

impl Room {
    /// Take the room for a copy of the file or link at `path`; `false` when none can be kept.
    fn take(&mut self, path: &Path) -> bool {
        let is_link = std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_symlink());
        let bytes = if is_link {
            0
        } else {
            let file = lumen_common::scratch::open_regular(path);
            match file.and_then(|file| file.metadata()) {
                Ok(meta) => meta.len(),
                Err(_) => return false,
            }
        };
        if self.files == 0 || bytes > self.bytes.min(MAX_GUARDED_BYTES) {
            return false;
        }
        self.files -= 1;
        self.bytes -= bytes;
        true
    }

    /// How many files at and below `path` could not be kept. A folder that cannot be listed
    /// counts as one.
    pub(super) fn would_lose(&mut self, path: &Path) -> usize {
        let lost = leaves(path);
        lost.iter().filter(|leaf| !self.take(leaf)).count()
    }
}

/// The files and links at and below `path`, links not followed, and the folders that cannot be
/// listed.
fn leaves(path: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut open = vec![path.to_path_buf()];
    while let Some(path) = open.pop() {
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => {
                let entries = std::fs::read_dir(&path)
                    .and_then(Iterator::collect::<Result<Vec<_>, std::io::Error>>);
                match entries {
                    Ok(entries) => open.extend(entries.iter().map(std::fs::DirEntry::path)),
                    Err(_) => found.push(path),
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            _ => found.push(path),
        }
    }
    found.sort();
    found
}

/// Where the content that a refusal takes away is kept.
pub(super) struct Backup<'a> {
    folder: PathBuf,
    vault: &'a Vault,
    room: Room,
    kept: usize,
    lost: Vec<PathBuf>,
}

impl<'a> Backup<'a> {
    pub(super) fn new(data_dir: &Path, vault: &'a Vault) -> Self {
        Self {
            folder: data_dir.join("reverted"),
            vault,
            room: Room::default(),
            kept: 0,
            lost: Vec::new(),
        }
    }

    /// Keep a copy of every file at and below `path`, which is about to be taken away.
    pub(super) fn keep(&mut self, path: &Path) {
        if std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir()) {
            lumen_common::scratch::open_up(path);
        }
        for leaf in leaves(path) {
            if self.room.take(&leaf) && self.write(&leaf).is_ok() {
                self.kept += 1;
            } else {
                self.lost.push(leaf);
            }
        }
    }

    fn write(&self, path: &Path) -> std::io::Result<()> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let state = State::of(path);
        let bytes = match (state.link, state.bytes) {
            (Some(target), _) => format!("a link to {}\n", target.display()).into_bytes(),
            (None, Some(bytes)) => bytes,
            (None, None) => return Err(std::io::Error::other("it cannot be read")),
        };
        std::fs::create_dir_all(&self.folder)?;
        let name = path
            .file_name()
            .map_or_else(Default::default, |name| name.to_string_lossy());
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        // The copy stays on disk: a secret the command wrote there is masked in it.
        std::fs::write(
            self.folder
                .join(format!("{}-{number}-{name}", std::process::id())),
            self.vault.masked(&bytes),
        )
    }

    /// The end of the sentence that says what was undone.
    pub(super) fn says(&self) -> String {
        let mut says = String::new();
        if self.kept > 0 {
            says = format!(
                "; the replaced content is kept in {}",
                self.folder.display()
            );
        }
        if !self.lost.is_empty() {
            says.push_str(&format!(
                "; {} of the files taken away could not be kept and are gone: {}",
                self.lost.len(),
                list(&self.lost)
            ));
        }
        says
    }
}
