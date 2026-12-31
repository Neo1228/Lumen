//! The system's change notifications (`FSEvents`, inotify, `ReadDirectoryChangesW`) through
//! `notify`. They cost nothing while the tree is quiet and arrive within milliseconds; where
//! they cannot be had, [`super::PollWatcher`] walks the tree instead.
//!
//! An inotify watch covers one folder, and a user has a limited number of them: on Linux each
//! folder is watched by itself, and the skipped ones (`node_modules`, `target`, `.git`) not at all.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use notify::event::ModifyKind;
use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};

use super::{SKIP_DIRS, WatchEvent, WatchKind};

/// A live watch of one root.
pub(super) struct Native {
    watcher: RecommendedWatcher,
    /// Which folder the root was when the watch began.
    identity: Option<(u64, u64)>,
    /// The system said the root went away, and its watch with it.
    root_gone: bool,
    /// The folders watched one by one; `None` when one recursive watch covers the tree.
    pub(super) folders: Option<BTreeSet<PathBuf>>,
    limit: usize,
}

impl Native {
    /// Watch `root`, handing every notification to `send`. `None` on a network drive, whose
    /// changes made elsewhere are not notified, or when the system refuses (watch limit).
    pub(super) fn start(
        root: &Path,
        send: impl Fn(notify::Result<Event>) + Send + 'static,
    ) -> Option<Self> {
        if on_network_drive(root) {
            return None;
        }
        Self::start_with(root, cfg!(target_os = "linux"), folder_limit(), send)
    }

    pub(super) fn start_with(
        root: &Path,
        per_folder: bool,
        limit: usize,
        send: impl Fn(notify::Result<Event>) + Send + 'static,
    ) -> Option<Self> {
        let config = Config::default().with_follow_symlinks(false);
        let mut native = Self {
            watcher: RecommendedWatcher::new(send, config).ok()?,
            identity: identity(root),
            root_gone: false,
            folders: per_folder.then(BTreeSet::new),
            limit,
        };
        let watching = if per_folder {
            native.add_tree(root, None)
        } else {
            native.watcher.watch(root, RecursiveMode::Recursive).is_ok()
        };
        watching.then_some(native)
    }

    /// Watch `top` and the folders under it. What they already hold is pushed to `found`: it may
    /// have appeared before the watch did. False when the system or the limit refuses.
    fn add_tree(&mut self, top: &Path, mut found: Option<&mut Vec<WatchEvent>>) -> bool {
        let Some(folders) = self.folders.as_mut() else {
            return true;
        };
        let mut waiting = vec![top.to_path_buf()];
        while let Some(folder) = waiting.pop() {
            if folders.len() >= self.limit && !folders.contains(&folder) {
                return false;
            }
            if self
                .watcher
                .watch(&folder, RecursiveMode::NonRecursive)
                .is_err()
            {
                // Gone again already is no refusal.
                if folder.is_dir() {
                    return false;
                }
                continue;
            }
            folders.insert(folder.clone());
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) && !skipped(&entry.file_name())
                {
                    waiting.push(path.clone());
                }
                if let Some(found) = found.as_deref_mut() {
                    found.push(WatchEvent {
                        path,
                        kind: WatchKind::Created,
                    });
                }
            }
        }
        true
    }

    /// Keep the per-folder watches in step with `events`, adding what new folders hold to them.
    /// False when a new folder cannot be watched.
    pub(super) fn follow(&mut self, events: &mut Vec<WatchEvent>) -> bool {
        if self.folders.is_none() {
            return true;
        }
        let mut found = Vec::new();
        for event in events.iter() {
            if event.kind == WatchKind::Removed {
                self.drop_tree(&event.path);
                continue;
            }
            let new = event.kind == WatchKind::Created
                || !self
                    .folders
                    .as_ref()
                    .is_some_and(|folders| folders.contains(&event.path));
            if new
                && event.path.file_name().is_some_and(|name| !skipped(name))
                && event
                    .path
                    .symlink_metadata()
                    .is_ok_and(|meta| meta.is_dir())
                && !self.add_tree(&event.path, Some(&mut found))
            {
                return false;
            }
        }
        events.append(&mut found);
        true
    }

    /// Forget the watches of a folder that is gone or has moved, with those under it.
    fn drop_tree(&mut self, top: &Path) {
        let Some(folders) = self.folders.as_mut() else {
            return;
        };
        let gone: Vec<PathBuf> = folders
            .range(top.to_path_buf()..)
            .take_while(|folder| folder.starts_with(top))
            .cloned()
            .collect();
        for folder in gone {
            // The system has often dropped it already.
            let _ = self.watcher.unwatch(&folder);
            folders.remove(&folder);
        }
    }

    /// The root was deleted, or another folder took its place: an inotify watch does not follow.
    pub(super) fn root_replaced(&self, root: &Path) -> bool {
        self.root_gone || identity(root) != self.identity
    }

    /// Note when `notified` says that the root was deleted or moved. A folder made in its place
    /// at once can get the same inode, so [`identity`] alone would miss it.
    pub(super) fn heed_root(&mut self, root: &Path, notified: &notify::Result<Event>) {
        self.root_gone |= notified.as_ref().is_ok_and(|event| {
            let left = matches!(
                event.kind,
                EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_))
            );
            left && event.paths.iter().any(|path| path == root)
        });
    }
}

fn skipped(name: &std::ffi::OsStr) -> bool {
    SKIP_DIRS.iter().any(|skipped| name == *skipped)
}

/// Half of what the user may watch in all, so that other programs keep theirs.
fn folder_limit() -> usize {
    const MOST: usize = 32_768;
    if !cfg!(target_os = "linux") {
        return MOST;
    }
    std::fs::read_to_string("/proc/sys/fs/inotify/max_user_watches")
        .ok()
        .and_then(|text| text.trim().parse::<usize>().ok())
        .map_or(4096, |all| (all / 2).min(MOST))
}

#[cfg(unix)]
fn identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt as _;
    path.metadata().ok().map(|meta| (meta.dev(), meta.ino()))
}

#[cfg(windows)]
fn identity(path: &Path) -> Option<(u64, u64)> {
    // The handle is closed again at once: an open one would keep the folder from going away.
    let folder = winapi_util::Handle::from_path_any(path).ok()?;
    let info = winapi_util::file::information(&folder).ok()?;
    Some((info.volume_serial_number(), info.file_index()))
}

#[cfg(not(any(unix, windows)))]
fn identity(path: &Path) -> Option<(u64, u64)> {
    path.is_dir().then_some((0, 0))
}

/// What one notification says about the workspace. `lost` is set when the system dropped events.
pub(super) fn translate(
    root: &Path,
    notified: notify::Result<Event>,
    events: &mut Vec<WatchEvent>,
    lost: &mut bool,
) {
    let Ok(event) = notified else {
        *lost = true;
        return;
    };
    *lost |= event.need_rescan();
    if event.kind.is_access() {
        return;
    }
    let created = matches!(event.kind, EventKind::Create(_));
    for path in event.paths {
        if !watched(root, &path) {
            continue;
        }
        // Flags of several changes arrive merged: what is on disk now decides.
        let kind = match path.symlink_metadata() {
            Err(_) => WatchKind::Removed,
            Ok(_) if created => WatchKind::Created,
            Ok(_) => WatchKind::Changed,
        };
        events.push(WatchEvent { path, kind });
    }
}

/// Inside the root and not inside a folder that is never watched.
fn watched(root: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(root) else {
        return false;
    };
    relative
        .parent()
        .is_some_and(|folders| folders.iter().all(|name| !skipped(name)))
}

/// "Look again at everything shown", for when changes may have gone unnoticed.
pub(super) fn look_again(root: &Path, dirs: &[PathBuf], files: &[PathBuf]) -> Vec<WatchEvent> {
    // A change is read as one of the entry's folder, so a folder is named by an entry in it.
    std::iter::once(root)
        .chain(dirs.iter().map(PathBuf::as_path))
        .map(|dir| dir.join(".lumen-rescan"))
        .chain(files.iter().cloned())
        .map(|path| WatchEvent {
            path,
            kind: WatchKind::Changed,
        })
        .collect()
}

#[cfg(target_os = "macos")]
fn on_network_drive(root: &Path) -> bool {
    lumen_core::proc::command("/bin/df")
        .args(["-T", "nfs,smbfs,afpfs,webdav"])
        .arg(root)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(target_os = "linux")]
fn on_network_drive(root: &Path) -> bool {
    const REMOTE: [&str; 6] = ["nfs", "nfs4", "cifs", "smb3", "fuse.sshfs", "9p"];
    let Ok(mounts) = std::fs::read_to_string("/proc/mounts") else {
        return false;
    };
    mounts
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(' ').skip(1);
            Some((fields.next()?, fields.next()?))
        })
        .filter(|(point, _)| root.starts_with(point))
        // The deepest mount point is the one the root is on.
        .max_by_key(|(point, _)| point.len())
        .is_some_and(|(_, kind)| REMOTE.contains(&kind))
}

#[cfg(windows)]
fn on_network_drive(root: &Path) -> bool {
    use std::path::{Component, Prefix};

    // Only the share forms: a canonicalized local path also starts with `\\`
    // (`\\?\C:\...`).
    matches!(
        root.components().next(),
        Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
    )
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn on_network_drive(_root: &Path) -> bool {
    false
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    #[test]
    fn a_canonical_local_folder_is_not_a_network_drive() {
        assert!(!on_network_drive(Path::new(r"\\?\C:\work")));
        assert!(!on_network_drive(Path::new(r"C:\work")));
        assert!(on_network_drive(Path::new(r"\\server\share\work")));
        assert!(on_network_drive(Path::new(r"\\?\UNC\server\share")));
    }
}
