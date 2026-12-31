//! A guarded folder as a whole: the folder itself, its folders and every file in them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use super::state::{State, Trace};
use super::watch::{Backup, Snapshot, Undone, identity, remove};

/// Files a refusal takes away of which a copy is kept; an agent can add any number.
const MOST_KEPT: usize = 64;

/// The type of a path and where it leads, a link not followed.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Place {
    Absent,
    Folder,
    Link(PathBuf),
    /// A file, or what cannot be looked at.
    Other,
}

impl Place {
    fn of(path: &Path) -> Self {
        match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.is_dir() => Self::Folder,
            Ok(meta) if meta.is_symlink() => {
                Self::Link(std::fs::read_link(path).unwrap_or_default())
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Self::Absent,
            _ => Self::Other,
        }
    }
}

/// A guarded folder as it was before a call.
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Tree {
    pub(super) folder: PathBuf,
    /// What the folder itself was.
    place: Place,
    /// The folders in it.
    folders: BTreeSet<PathBuf>,
    files: Vec<Snapshot>,
    /// How often Lumen had replaced the folder.
    #[serde(skip)]
    generation: u64,
}

/// One entry of a folder that is not as it was.
pub(super) struct Change {
    pub(super) path: PathBuf,
    what: What,
    /// What was seen there, to tell a later change.
    seen: Option<Trace>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    /// A folder is gone, was replaced or can no longer be listed.
    Folder,
    /// It was not there before.
    Added,
    /// The file with this number.
    File(usize),
}

/// What is in a folder now, without what is below a new folder.
#[derive(Default)]
struct Listing {
    folders: BTreeSet<PathBuf>,
    leaves: BTreeSet<PathBuf>,
    /// Folders that cannot be listed.
    closed: BTreeSet<PathBuf>,
}

/// List `folder` and those folders below it that `enter` names. Links are not followed.
fn listing(folder: &Path, enter: &dyn Fn(&Path) -> bool) -> Listing {
    let mut found = Listing::default();
    let mut open = vec![folder.to_path_buf()];
    while let Some(folder) = open.pop() {
        let entries = std::fs::read_dir(&folder).and_then(Iterator::collect::<Result<Vec<_>, _>>);
        let Ok(entries) = entries else {
            found.closed.insert(folder);
            continue;
        };
        for entry in entries {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                if enter(&path) {
                    open.push(path.clone());
                }
                found.folders.insert(path);
            } else {
                found.leaves.insert(path);
            }
        }
    }
    found
}

/// Let the owner list and change every folder from `path` down, so that it can be removed.
pub(super) fn open_up(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mut open = vec![path.to_path_buf()];
        while let Some(folder) = open.pop() {
            let Ok(meta) = std::fs::symlink_metadata(&folder) else {
                continue;
            };
            let mode = meta.permissions().mode();
            if mode & 0o700 != 0o700 {
                // Removing or listing it reports what this could not do.
                let _ = std::fs::set_permissions(
                    &folder,
                    std::fs::Permissions::from_mode(mode | 0o700),
                );
            }
            let below = std::fs::read_dir(&folder).into_iter().flatten().flatten();
            open.extend(
                below
                    .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
                    .map(|entry| entry.path()),
            );
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

impl Tree {
    pub(super) fn of(folder: PathBuf) -> Self {
        let place = Place::of(&folder);
        let now = if place == Place::Folder {
            listing(&folder, &|_| true)
        } else {
            Listing::default()
        };
        Self {
            place,
            folders: now.folders,
            files: now.leaves.into_iter().map(Snapshot::of).collect(),
            generation: lumen_common::guarded::generation(&folder),
            folder,
        }
    }

    pub(super) fn read_generation(&mut self) {
        self.generation = lumen_common::guarded::generation(&self.folder);
    }

    /// What is not as it was, a folder before what is in it. Nothing when Lumen itself replaced
    /// the folder meanwhile, as an update of a plugin does. `written` limits the look to the files
    /// a file tool named.
    pub(super) fn changes(&self, written: Option<&[String]>) -> Vec<Change> {
        if lumen_common::guarded::generation(&self.folder) != self.generation {
            return Vec::new();
        }
        let change = |path: &Path, what| Change {
            seen: Trace::of(path),
            path: path.to_path_buf(),
            what,
        };
        let mut found = Vec::new();
        if Place::of(&self.folder) != self.place {
            // Whatever is in what stands there now goes with it.
            found.push(change(&self.folder, What::Folder));
        } else if self.place == Place::Folder {
            let now = listing(&self.folder, &|path| self.folders.contains(path));
            let folders = self.folders.iter().chain([&self.folder]);
            for folder in folders {
                if now.closed.contains(folder)
                    || (*folder != self.folder && !now.folders.contains(folder))
                {
                    found.push(change(folder, What::Folder));
                }
            }
            let known: BTreeSet<&Path> =
                self.files.iter().map(|file| file.path.as_path()).collect();
            let replaced = |path: &Path| self.folders.contains(path);
            let added = now
                .folders
                .iter()
                .filter(|path| !self.folders.contains(*path));
            let leaves = now
                .leaves
                .iter()
                .filter(|path| !known.contains(path.as_path()) && !replaced(path));
            found.extend(added.chain(leaves).map(|path| change(path, What::Added)));
            for (number, file) in self.files.iter().enumerate() {
                if State::of(&file.path) != file.state {
                    found.push(change(&file.path, What::File(number)));
                }
            }
        }
        if let Some(files) = written {
            found.retain(|change| {
                let own = match change.what {
                    What::File(number) => self.files[number].identity.clone(),
                    _ => identity(&change.path),
                };
                files
                    .iter()
                    .any(|file| *file == own || Path::new(file).starts_with(&own))
            });
        }
        found
    }

    /// Make the folder what it was: take away what was added, however much it is, and write back
    /// what was changed or lost. What changed again since `changes` were seen is left.
    pub(super) fn restore(&self, changes: &[Change], backup: &Backup<'_>, undone: &mut Undone) {
        // Looked at before the first repair, which itself touches the folders around it.
        let (same, again): (Vec<&Change>, Vec<&Change>) = changes
            .iter()
            .partition(|change| Trace::of(&change.path) == change.seen);
        for change in again {
            undone.left(&change.path);
        }
        if self.place == Place::Folder && Place::of(&self.folder) == Place::Folder {
            open_up(&self.folder);
        }
        let mut budget = MOST_KEPT;
        let mut keep = |path: &Path| {
            let below = match Place::of(path) {
                Place::Folder => listing(path, &|_| true).leaves,
                _ => BTreeSet::from([path.to_path_buf()]),
            };
            let mut kept = Ok(());
            for leaf in below.iter().take(budget) {
                kept = kept.and(backup.keep(leaf));
            }
            budget = budget.saturating_sub(below.len());
            kept
        };
        // Files to write back, and why.
        let mut files: BTreeMap<usize, &Path> = BTreeMap::new();
        for change in same {
            let path = change.path.as_path();
            match change.what {
                What::File(number) => {
                    files.insert(number, path);
                }
                What::Added => {
                    let kept = keep(path);
                    match remove(path) {
                        Ok(()) => {
                            undone.restored.push(path.to_path_buf());
                            undone.kept(path, kept);
                        }
                        Err(error) => undone.failed(path, &error),
                    }
                }
                What::Folder => {
                    let place = if path == self.folder {
                        &self.place
                    } else {
                        &Place::Folder
                    };
                    let kept = keep(path);
                    match put_place(path, place) {
                        Ok(()) => {
                            undone.restored.push(path.to_path_buf());
                            undone.kept(path, kept);
                        }
                        Err(error) => {
                            undone.failed(path, &error);
                            continue;
                        }
                    }
                    for folder in self.folders.iter().filter(|known| known.starts_with(path)) {
                        if let Err(error) = put_place(folder, &Place::Folder) {
                            undone.failed(folder, &error);
                        }
                    }
                    // Seen through a link they may have looked unchanged.
                    let inside = self.files.iter().enumerate();
                    let inside = inside.filter(|(_, file)| file.path.starts_with(path));
                    files.extend(inside.map(|(number, _)| (number, path)));
                }
            }
        }
        for (number, reason) in files {
            let file = &self.files[number];
            if State::of(&file.path) == file.state {
                continue;
            }
            let kept = keep(&file.path);
            match file.restore() {
                Ok(()) => {
                    // A folder put back already stands for its files.
                    if reason == file.path {
                        undone.restored.push(file.path.clone());
                    }
                    undone.kept(&file.path, kept);
                }
                Err(error) => undone.failed(&file.path, &error),
            }
        }
        // Listing a closed folder shows only now what was added in it.
        let left = listing(&self.folder, &|path| self.folders.contains(path));
        if changes.iter().any(|change| change.what == What::Folder) && self.place == Place::Folder {
            let known: BTreeSet<&Path> =
                self.files.iter().map(|file| file.path.as_path()).collect();
            let more = left
                .folders
                .iter()
                .filter(|path| !self.folders.contains(*path))
                .chain(
                    left.leaves
                        .iter()
                        .filter(|path| !known.contains(path.as_path())),
                );
            for path in more {
                if let Err(error) = remove(path) {
                    undone.failed(path, &error);
                }
            }
        }
    }
}

/// Make `path` what `place` says. A folder that is there keeps what is in it.
fn put_place(path: &Path, place: &Place) -> std::io::Result<()> {
    if *place == Place::Folder && Place::of(path) == Place::Folder {
        open_up(path);
        return Ok(());
    }
    remove(path)?;
    match place {
        Place::Absent => Ok(()),
        Place::Folder => std::fs::create_dir_all(path),
        #[cfg(unix)]
        Place::Link(target) => std::os::unix::fs::symlink(target, path),
        _ => Err(std::io::Error::other("it cannot be put back")),
    }
}
