//! Small filesystem helpers shared by the JSON-backed stores.

use std::path::Path;

pub use lumen_common::fs_atomic::{
    Step, hold, release, sync_file, write_atomic, write_atomic_steps, write_private,
    write_private_with, write_private_with_parents,
};
pub use lumen_common::proc::is_executable;
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;

pub use lumen_common::store_file::{
    Loaded, claim_data_folder, corrupt_copy_path, load_json, load_json_capped, load_store,
    preserve_corrupt, read_text, take_unreadable, take_unreadable_in,
};

/// Let whoever may read the file at `path` also run it; does nothing where files carry no mode.
pub fn set_executable(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mut permissions = std::fs::metadata(path)?.permissions();
        let mode = permissions.mode();
        permissions.set_mode(mode | ((mode & 0o444) >> 2));
        std::fs::set_permissions(path, permissions)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

/// Create `dir` (and its parents) owner-only (`0700` on Unix) and tighten an existing one that
/// is open to group or others. For directories the application owns, such as its data dir.
pub fn ensure_private_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        let meta = std::fs::metadata(dir)?;
        if meta.permissions().mode() & 0o077 != 0 {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }
    #[cfg(not(unix))]
    std::fs::create_dir_all(dir)
}

/// Three-way merge of two JSON values: `mine` where it differs from `base` (a removed key or
/// item counts), otherwise `disk`. Objects merge key by key and lists item by item, so two
/// windows that each added an entry both keep theirs. Of two changes to one value, `mine` wins.
#[must_use]
pub fn merge_keys(base: &Value, mine: &Value, disk: Value) -> Value {
    match (mine, disk) {
        (Value::Object(mine), Value::Object(mut merged)) => {
            let base = base.as_object();
            let keys: Vec<&String> = mine
                .keys()
                .chain(base.into_iter().flat_map(|base| base.keys()))
                .collect();
            for key in keys {
                let value = mine.get(key);
                let was = base.and_then(|base| base.get(key));
                if value == was {
                    continue;
                }
                match value {
                    Some(value) => {
                        let value = match merged.remove(key) {
                            Some(theirs) => merge_keys(was.unwrap_or(&Value::Null), value, theirs),
                            None => value.clone(),
                        };
                        merged.insert(key.clone(), value);
                    }
                    None => {
                        merged.remove(key);
                    }
                }
            }
            Value::Object(merged)
        }
        (Value::Array(mine), Value::Array(disk)) => {
            let base = base.as_array().map(Vec::as_slice).unwrap_or_default();
            Value::Array(merge_items(base, mine, disk))
        }
        (mine, disk) if mine == base => disk,
        (mine, _) => mine.clone(),
    }
}

/// The list form of [`merge_keys`]. The order is that of whoever reordered: mine when I did,
/// else the disk's; what the other side added follows.
fn merge_items(base: &[Value], mine: &[Value], disk: Vec<Value>) -> Vec<Value> {
    let reordered = !mine
        .iter()
        .filter(|item| base.contains(item))
        .eq(base.iter().filter(|item| mine.contains(item)));
    let removed_by_me = |item: &Value| base.contains(item) && !mine.contains(item);
    let added_by_me = |item: &&Value| !base.contains(item) && !disk.contains(item);
    if reordered {
        let mut merged: Vec<Value> = mine
            .iter()
            .filter(|item| !base.contains(item) || disk.contains(item))
            .cloned()
            .collect();
        merged.extend(
            disk.into_iter()
                .filter(|item| !base.contains(item) && !mine.contains(item)),
        );
        merged
    } else {
        let added: Vec<Value> = mine.iter().filter(added_by_me).cloned().collect();
        let mut merged: Vec<Value> = disk
            .into_iter()
            .filter(|item| !removed_by_me(item))
            .collect();
        merged.extend(added);
        merged
    }
}

/// How long a save waits for another window to finish writing the same file.
const SHARED_LOCK_WAIT: Duration = Duration::from_secs(2);

/// What one window remembers of a settings file that other windows write too, so that a save
/// keeps their changes. Kept inside the settings value; it never takes part in comparisons.
#[derive(Clone, Debug, Default)]
pub struct SharedFile {
    /// The settings as this window last read or wrote them.
    base: Value,
    /// Modification time and length of the file then.
    stamp: Option<(SystemTime, u64)>,
    /// When `stamp` was first seen, until it is old enough to be trusted ([`STAMP_SETTLES`]).
    unsettled: Option<Instant>,
}

/// Two writes this close together can leave the same time and length: file times advance in
/// steps, of two seconds at worst.
const STAMP_SETTLES: Duration = Duration::from_secs(2);

impl PartialEq for SharedFile {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for SharedFile {}

fn file_stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// The value stored at `path`; `None` when there is none to merge with.
fn stored_object(path: &Path, cap: u64) -> Option<Value> {
    let parse = |bytes: &[u8]| {
        serde_json::from_slice::<Value>(bytes)
            .ok()
            .filter(|value| value.is_object() || value.is_array())
    };
    match load_store(path, cap, parse) {
        Loaded::Ok(value) => Some(value),
        // A damaged file was copied aside by the read.
        Loaded::Missing | Loaded::Corrupt => None,
    }
}

impl SharedFile {
    /// Remember `value`, just read from `path`.
    #[must_use]
    pub fn read<T: serde::Serialize>(path: &Path, value: &T) -> Self {
        Self {
            base: serde_json::to_value(value).unwrap_or_default(),
            stamp: file_stamp(path),
            unsettled: Some(Instant::now()),
        }
    }

    /// Write `mine` to `path` under its lock, merged with what other windows wrote since the
    /// last read. `mine` becomes the merged settings, parsed by `parse` from their JSON.
    ///
    /// # Errors
    /// The folder, the lock or the file cannot be written.
    pub fn save<T: serde::Serialize>(
        &mut self,
        path: &Path,
        cap: u64,
        mine: &mut T,
        parse: impl FnOnce(&str) -> Option<T>,
    ) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut lock_path = path.as_os_str().to_owned();
        lock_path.push(".lock");
        // Not `FileLock::acquire`: a folder that cannot be written must say so, not "busy".
        let _lock = lumen_common::fslock::lock_file(Path::new(&lock_path), SHARED_LOCK_WAIT)?;
        if let Some(disk) = stored_object(path, cap) {
            self.adopt(mine, disk, parse)?;
        }
        write_atomic(path, serde_json::to_string_pretty(mine)?)?;
        *self = Self::read(path, mine);
        Ok(())
    }

    /// Take over what another window wrote since the last read. True when `mine` changed.
    pub fn refresh<T: serde::Serialize>(
        &mut self,
        path: &Path,
        cap: u64,
        mine: &mut T,
        parse: impl FnOnce(&str) -> Option<T>,
    ) -> bool {
        let stamp = file_stamp(path);
        if stamp != self.stamp {
            self.stamp = stamp;
            self.unsettled = Some(Instant::now());
        } else if let Some(since) = self.unsettled {
            // Read once more after the time is up: the last look covers all writes before it.
            if since.elapsed() >= STAMP_SETTLES {
                self.unsettled = None;
            }
        } else {
            return false;
        }
        let Some(disk) = stored_object(path, cap) else {
            return false;
        };
        self.adopt(mine, disk, parse).unwrap_or(false)
    }

    /// Merge `disk` into `mine`; the disk version becomes the new base, so an unwritten change
    /// stays one.
    fn adopt<T: serde::Serialize>(
        &mut self,
        mine: &mut T,
        disk: Value,
        parse: impl FnOnce(&str) -> Option<T>,
    ) -> std::io::Result<bool> {
        let current = serde_json::to_value(&*mine)?;
        let merged = merge_keys(&self.base, &current, disk.clone());
        self.base = disk;
        if merged == current {
            return Ok(false);
        }
        match parse(&merged.to_string()) {
            Some(value) => {
                *mine = value;
                Ok(true)
            }
            None => Ok(false),
        }
    }
}

/// Exclusive cross-process lock: an OS file lock on `path`. The operating system releases it when
/// the holder drops it, exits or crashes, so no holder is ever judged stale and none can be
/// robbed. The file itself stays: removing it would let two holders lock two files of one name.
#[derive(Debug)]
pub struct FileLock {
    _file: std::fs::File,
}

impl FileLock {
    /// Wait up to `timeout` for the lock. `None` means the timeout elapsed or the file cannot be
    /// opened.
    pub fn acquire(path: &Path, timeout: Duration) -> Option<Self> {
        lumen_common::fslock::lock_file(path, timeout)
            .ok()
            .map(|file| Self { _file: file })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_shared_file_in_a_read_only_folder_says_why() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-shared", "readonly");
        let mode = |bits| std::fs::set_permissions(&*dir, std::fs::Permissions::from_mode(bits));
        assert!(mode(0o500).is_ok());
        let mut value = serde_json::json!({});
        let saved = SharedFile::default().save(&dir.join("x.json"), 64, &mut value, |_| None);
        assert!(mode(0o700).is_ok());
        assert_eq!(
            saved.err().map(|err| err.kind()),
            Some(std::io::ErrorKind::PermissionDenied)
        );
    }

    fn temp(tag: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::TestDir::with_prefix("lumen-fsutil", tag)
    }

    #[cfg(unix)]
    fn mode_of(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[cfg(unix)]
    #[test]
    fn private_files_and_dirs_are_owner_only() {
        let root = temp("private");
        let dir = root.join("data/nested");
        ensure_private_dir(&dir).unwrap();
        assert_eq!(mode_of(&dir), 0o700);
        assert_eq!(mode_of(&root.join("data")), 0o700);
        let file = dir.join("sessions.json");
        write_private(&file, "{}").unwrap();
        assert_eq!(mode_of(&file), 0o600);
        // Replacing keeps it private, and no temp file is left behind.
        write_private(&file, "{\"a\":1}").unwrap();
        assert_eq!(mode_of(&file), 0o600);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        // An existing open directory is tightened.
        let loose = root.join("loose");
        std::fs::create_dir(&loose).unwrap();
        std::fs::set_permissions(&loose, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        ensure_private_dir(&loose).unwrap();
        assert_eq!(mode_of(&loose), 0o700);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_keeps_the_mode_of_the_file_it_replaces() {
        let dir = temp("mode");
        let script = dir.join("run.sh");
        std::fs::write(&script, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        write_atomic(&script, "#!/bin/sh\necho hi\n").unwrap();
        assert_eq!(mode_of(&script), 0o755);
        // A new file is an ordinary one, not owner-only.
        let fresh = dir.join("notes.txt");
        write_atomic(&fresh, "x").unwrap();
        assert_ne!(
            mode_of(&fresh) & 0o044,
            0,
            "readable by the group/others as usual"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_write_leaves_the_old_file_and_no_temp_file() {
        let dir = temp("atomic");
        let target = dir.join("store.json");
        write_atomic(&target, "old").unwrap();
        // The target is a directory now: the rename fails after the temp file was written.
        let blocked = dir.join("blocked");
        std::fs::create_dir(&blocked).unwrap();
        assert!(write_atomic(&blocked, "new").is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "old");
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            names.iter().all(|name| !name.contains(".tmp-")),
            "{names:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lock_is_exclusive_and_released_on_drop() {
        let dir = temp("excl");
        let path = dir.join("x.lock");
        let first = FileLock::acquire(&path, Duration::from_millis(50));
        assert!(first.is_some());
        assert!(FileLock::acquire(&path, Duration::from_millis(40)).is_none());
        drop(first);
        assert!(FileLock::acquire(&path, Duration::from_millis(50)).is_some());
    }

    #[test]
    fn a_leftover_file_is_free_and_a_held_lock_is_never_taken_over_however_old() {
        use std::time::{Duration, SystemTime};
        let dir = temp("old");
        let path = dir.join("x.lock");
        std::fs::write(&path, "4294967295:0:0").unwrap();
        let held = FileLock::acquire(&path, Duration::from_millis(50)).expect("nobody holds it");
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(3600))
            .unwrap();
        assert!(FileLock::acquire(&path, Duration::from_millis(40)).is_none());
        drop(held);
    }

    #[test]
    fn a_save_keeps_what_another_window_changed() {
        use std::collections::BTreeMap;
        type Settings = BTreeMap<String, u32>;
        let dir = temp("shared");
        let path = dir.join("s.json");
        let parse = |text: &str| serde_json::from_str::<Settings>(text).ok();
        let start: Settings = [("a", 1), ("b", 1), ("c", 1)]
            .map(|(key, value)| (key.to_owned(), value))
            .into();
        write_atomic(&path, serde_json::to_string(&start).unwrap()).unwrap();
        let (mut first, mut second) = (start.clone(), start);
        let mut first_file = SharedFile::read(&path, &first);
        let mut second_file = SharedFile::read(&path, &second);
        first.insert("a".to_owned(), 2);
        first.remove("c");
        first_file.save(&path, 1024, &mut first, parse).unwrap();
        second.insert("b".to_owned(), 3);
        second_file.save(&path, 1024, &mut second, parse).unwrap();
        let both: Settings = [("a".to_owned(), 2), ("b".to_owned(), 3)].into();
        assert_eq!(second, both);
        assert!(first_file.refresh(&path, 1024, &mut first, parse));
        assert_eq!(first, both);
        assert!(!first_file.refresh(&path, 1024, &mut first, parse));
        // The same key: the last writer wins.
        first.insert("a".to_owned(), 7);
        first_file.save(&path, 1024, &mut first, parse).unwrap();
        second.insert("a".to_owned(), 9);
        second_file.save(&path, 1024, &mut second, parse).unwrap();
        assert_eq!(second.get("a"), Some(&9));
    }

    #[test]
    fn a_change_that_leaves_time_and_length_alone_is_still_seen() {
        let dir = temp("same-stamp");
        let path = dir.join("s.json");
        let parse = |text: &str| serde_json::from_str::<Value>(text).ok();
        let mut mine = serde_json::json!({"a": 1});
        std::fs::write(&path, r#"{"a":1}"#).unwrap();
        let mut file = SharedFile::read(&path, &mine);
        let time = std::fs::metadata(&path).unwrap().modified().unwrap();
        assert!(!file.refresh(&path, 1024, &mut mine, parse));
        std::fs::write(&path, r#"{"a":2}"#).unwrap();
        let written = std::fs::File::options().write(true).open(&path).unwrap();
        written.set_modified(time).unwrap();
        assert!(file.refresh(&path, 1024, &mut mine, parse));
        assert_eq!(mine, serde_json::json!({"a": 2}));
    }

    #[test]
    fn a_damaged_store_is_kept_aside_and_is_not_a_missing_one() {
        let dir = temp("loaded");
        let path = dir.join("store.json");
        let parse = |bytes: &[u8]| std::str::from_utf8(bytes).ok()?.parse::<u32>().ok();
        assert_eq!(load_store(&path, 16, parse), Loaded::Missing);
        std::fs::write(&path, "7").unwrap();
        assert_eq!(load_store(&path, 16, parse), Loaded::Ok(7));
        std::fs::write(&path, "seven").unwrap();
        assert_eq!(load_store(&path, 16, parse), Loaded::Corrupt);
        assert_eq!(
            std::fs::read_to_string(corrupt_copy_path(&path)).unwrap(),
            "seven"
        );
        std::fs::write(&path, "1".repeat(32)).unwrap();
        assert_eq!(load_store(&path, 16, parse), Loaded::Corrupt);
    }

    #[test]
    fn every_damaged_content_gets_a_copy_and_the_oldest_leaves() {
        let dir = temp("copies");
        let path = dir.join("store.json");
        for text in ["one", "one", "two", "three", "four"] {
            std::fs::write(&path, text).unwrap();
            preserve_corrupt(&path);
        }
        let kept: Vec<String> = ["corrupt", "corrupt.1", "corrupt.2", "corrupt.3"]
            .iter()
            .filter_map(|end| std::fs::read_to_string(dir.join(format!("store.json.{end}"))).ok())
            .collect();
        assert_eq!(kept, ["four", "three", "two"]);
        assert_eq!(take_unreadable().iter().filter(|p| **p == path).count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_store_that_cannot_be_copied_is_not_replaced() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = temp("held");
        let path = dir.join("store.json");
        std::fs::write(&path, "mine").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read(&path).is_ok() {
            return; // Running with rights that ignore modes.
        }
        let parse = |_: &[u8]| Some(0_u32);
        assert_eq!(load_store(&path, 16, parse), Loaded::Corrupt);
        assert!(write_private(&path, "empty").is_err());
        assert!(write_atomic(&path, "empty").is_err());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "mine");
        assert_eq!(load_store(&path, 16, parse), Loaded::Ok(0));
        write_private(&path, "new").unwrap();
    }
}
