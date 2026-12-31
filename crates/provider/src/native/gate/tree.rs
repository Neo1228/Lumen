//! A guarded folder as a whole: the folder itself, its folders and every file in them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use super::keep::{Backup, Room};
use super::state::{Home, State, Trace, moved, real};
use super::watch::{Snapshot, Undone, identity, remove};
use lumen_common::scratch::open_up;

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
    home: Home,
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

impl Tree {
    pub(super) fn of(folder: PathBuf) -> Self {
        let place = Place::of(&folder);
        let now = if place == Place::Folder {
            listing(&folder, &|_| true)
        } else {
            Listing::default()
        };
        Self {
            home: Home::of(&folder),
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
        // The count belongs to where the folder really is, so it says nothing about another place.
        if !self.home.moved() && lumen_common::guarded::generation(&self.folder) != self.generation
        {
            return Vec::new();
        }
        let change = |path: &Path, what| Change {
            seen: Trace::of(path),
            path: path.to_path_buf(),
            what,
        };
        let mut found = Vec::new();
        if self.home.moved() || Place::of(&self.folder) != self.place {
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

    /// Why nothing in the folder can be put back; `None` when it can.
    pub(super) fn stuck(&self) -> Option<String> {
        (!self.is_ours(&self.folder)).then(|| self.home.why())
    }

    /// Whether `path`, the folder or something in it, still is inside the folder that was recorded.
    /// Nothing is written or removed anywhere else.
    fn is_ours(&self, path: &Path) -> bool {
        let above = self.folder.parent().unwrap_or(&self.folder);
        let home = self.home.real.as_ref();
        let expected = home.and_then(|home| Some(home.join(path.strip_prefix(above).ok()?)));
        // A link at `path` itself is not followed: only where it is counts.
        let found = path
            .parent()
            .and_then(real)
            .and_then(|parent| Some(parent.join(path.file_name()?)));
        expected.is_some() && found == expected
    }

    /// Whether undoing `change` takes away what is at its path now. A folder that is only closed
    /// is opened again.
    fn takes_away(&self, change: &Change) -> bool {
        let was = if change.path == self.folder {
            &self.place
        } else {
            &Place::Folder
        };
        change.what != What::Folder
            || *was != Place::Folder
            || Place::of(&change.path) != Place::Folder
    }

    /// How many files undoing `changes` deletes without a copy.
    pub(super) fn would_lose(&self, changes: &[Change], room: &mut Room) -> usize {
        changes
            .iter()
            .filter(|change| self.is_ours(&change.path) && self.takes_away(change))
            .map(|change| room.would_lose(&change.path))
            .sum()
    }

    /// Make the folder what it was: take away what was added, however much it is, and write back
    /// what was changed or lost. What changed again since `changes` were seen is left.
    pub(super) fn restore(&self, changes: &[Change], backup: &mut Backup<'_>, undone: &mut Undone) {
        // Looked at before the first repair, which itself touches the folders around it.
        let (same, again): (Vec<&Change>, Vec<&Change>) = changes
            .iter()
            .partition(|change| Trace::of(&change.path) == change.seen);
        for change in again {
            undone.left(&change.path);
        }
        // Asked anew before every step: the commands of a turn may still run.
        if !self.is_ours(&self.folder) {
            undone.failed(&self.folder, &moved(&self.home.why()));
            return;
        }
        if self.place == Place::Folder && Place::of(&self.folder) == Place::Folder {
            open_up(&self.folder);
        }
        // Files to write back, and why.
        let mut files: BTreeMap<usize, &Path> = BTreeMap::new();
        for change in same {
            let path = change.path.as_path();
            if !self.is_ours(path) {
                undone.failed(
                    path,
                    &moved("a folder on the way to it now leads elsewhere"),
                );
                continue;
            }
            match change.what {
                What::File(number) => {
                    files.insert(number, path);
                }
                What::Added => {
                    backup.keep(path);
                    match remove(path) {
                        Ok(()) => {
                            undone.restored.push(path.to_path_buf());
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
                    if self.takes_away(change) {
                        backup.keep(path);
                    }
                    match put_place(path, place) {
                        Ok(()) => {
                            undone.restored.push(path.to_path_buf());
                        }
                        Err(error) => {
                            undone.failed(path, &error);
                            continue;
                        }
                    }
                    for folder in self.folders.iter().filter(|known| known.starts_with(path)) {
                        if !self.is_ours(folder) {
                            undone.failed(
                                folder,
                                &moved("a folder on the way to it now leads elsewhere"),
                            );
                            continue;
                        }
                        if Place::of(folder) != Place::Folder {
                            backup.keep(folder);
                        }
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
            if self.is_ours(&file.path) {
                backup.keep(&file.path);
            }
            match file.restore() {
                Ok(()) => {
                    // A folder put back already stands for its files.
                    if reason == file.path {
                        undone.restored.push(file.path.clone());
                    }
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
                if !self.is_ours(path) {
                    undone.failed(
                        path,
                        &moved("a folder on the way to it now leads elsewhere"),
                    );
                    continue;
                }
                backup.keep(path);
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
