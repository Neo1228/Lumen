//! The system's change notifications (`FSEvents`, inotify, `ReadDirectoryChangesW`) through
//! `notify`. They cost nothing while the tree is quiet and arrive within milliseconds; where
//! they cannot be had, [`super::PollWatcher`] walks the tree instead.

use std::path::{Path, PathBuf};

use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};

use super::{SKIP_DIRS, WatchEvent, WatchKind};

/// A live recursive watch of one root.
pub(super) struct Native {
    /// Held to keep the watch: dropping it ends the events.
    _watcher: RecommendedWatcher,
    /// Which folder the root was when the watch began.
    identity: Option<(u64, u64)>,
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
        let config = Config::default().with_follow_symlinks(false);
        let mut watcher = RecommendedWatcher::new(send, config).ok()?;
        watcher.watch(root, RecursiveMode::Recursive).ok()?;
        Some(Self {
            _watcher: watcher,
            identity: identity(root),
        })
    }

    /// The root was deleted, or another folder took its place: an inotify watch does not follow.
    pub(super) fn root_replaced(&self, root: &Path) -> bool {
        identity(root) != self.identity
    }
}

#[cfg(unix)]
fn identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt as _;
    path.metadata().ok().map(|meta| (meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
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
    relative.parent().is_some_and(|folders| {
        folders
            .iter()
            .all(|name| !SKIP_DIRS.iter().any(|skipped| name == *skipped))
    })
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

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn on_network_drive(root: &Path) -> bool {
    // UNC paths: `\\server\share`.
    root.as_os_str().as_encoded_bytes().starts_with(br"\\")
}
