//! Keeping a path closed that does not exist yet.
//!
//! Seatbelt denies a name; bubblewrap and Windows protect a file or folder, so what is missing
//! could be made by the command. For the time of a command Lumen puts an empty stand-in there,
//! which the sandbox then keeps read-only, and takes it away again at the end.
//!
//! Commands overlap, also those of different Lumen processes, and a stand-in that goes while
//! one of them runs opens the path to it. So each folder with stand-ins has a record, the names
//! Lumen made, and a lock file that every command relying on them holds. Whoever can lock it
//! alone is the last and cleans up; after a crash the next command does.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use crate::fslock::lock_file;

/// Below Lumen's data folder, which no confined command reaches.
pub(crate) const RECORDS: &str = "sandbox-holds";
/// Making and removing stand-ins takes milliseconds.
const TURN_WAIT: Duration = Duration::from_secs(20);
/// The suffix of a lock file; the record beside it ends with `.json`.
const HELD: &str = "held";

/// What stands where nothing is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StandIn {
    /// An empty folder, which git does not show.
    Folder,
    /// A file with this text.
    File(&'static str),
}

/// A path that must be kept closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Wanted {
    pub path: PathBuf,
    pub stand_in: StandIn,
}

/// The stand-ins a running command relies on. Drop it when the command has ended, not before.
#[derive(Debug, Default)]
#[must_use = "the protection of missing files ends when this is dropped"]
pub struct Hold {
    records: PathBuf,
    locks: Vec<(PathBuf, File)>,
    /// For the Windows helper, which is told the environment of the command with the policy.
    pub(super) request: Option<Value>,
    /// The command's variables travel under other names and are set inside the sandbox.
    pub(super) carries: bool,
}

/// Make what is missing of `wanted`. Returns the paths that are there to be protected: all of
/// them, except in a folder that cannot be written at all.
///
/// # Errors
///
/// A path is a link, or cannot be kept closed; the command must not run.
pub(super) fn hold(data_dir: &Path, wanted: &[Wanted]) -> Result<(Hold, Vec<PathBuf>), String> {
    let failed = |err: std::io::Error| format!("cannot protect files that do not exist: {err}");
    let data_dir = lasting(data_dir).map_err(failed)?;
    let records = data_dir.join(RECORDS);
    std::fs::create_dir_all(&data_dir).map_err(failed)?;
    crate::scratch::private_folder(&records).map_err(failed)?;
    let mut held = Hold {
        records,
        locks: Vec::new(),
        request: None,
        carries: false,
    };
    let turn = lock_file(&held.records.join(".lock"), TURN_WAIT).map_err(failed)?;
    sweep(&held.records);
    let there = held.take_all(wanted);
    // Before `held` may be dropped, which takes the turn again.
    drop(turn);
    let mut there = there?;
    there.sort();
    Ok((held, there))
}

#[cfg(not(any(test, feature = "test-support")))]
fn lasting(data_dir: &Path) -> std::io::Result<PathBuf> {
    Ok(data_dir.to_path_buf())
}

/// A test build writes nothing into the home folder it was given in place of the real one.
#[cfg(any(test, feature = "test-support"))]
fn lasting(data_dir: &Path) -> std::io::Result<PathBuf> {
    let stand_in = data_dir.ancestors().any(|folder| {
        folder
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("lumen-test-home-"))
    });
    if stand_in {
        crate::scratch::Folder::Secret.path()
    } else {
        Ok(data_dir.to_path_buf())
    }
}

impl Hold {
    /// Call on the command of a [`Confined`](super::Confined) when its environment is set, last
    /// before it starts: what is set on it is moved into the sandbox, so that none of it acts on
    /// the helper outside. Without this the Windows helper has no policy and runs nothing.
    pub fn complete(&mut self, command: &mut std::process::Command) {
        if self.carries {
            super::inside::carry(command);
        }
        if let Some(request) = self.request.take() {
            super::windows::complete(request, command);
        }
    }

    fn take_all(&mut self, wanted: &[Wanted]) -> Result<Vec<PathBuf>, String> {
        let mut there = Vec::new();
        let mut folders: BTreeMap<&Path, Vec<&Wanted>> = BTreeMap::new();
        for entry in wanted {
            no_link(&entry.path)?;
            if let Some(folder) = entry.path.parent() {
                folders.entry(folder).or_default().push(entry);
            }
        }
        for (folder, entries) in folders {
            self.take(folder, &entries, &mut there)?;
        }
        Ok(there)
    }

    fn take(
        &mut self,
        folder: &Path,
        entries: &[&Wanted],
        there: &mut Vec<PathBuf>,
    ) -> Result<(), String> {
        let named = folder
            .to_str()
            .ok_or("the name of a folder is not valid text, so its files cannot be protected")?;
        let record = self.records.join(format!(
            "{}.{HELD}",
            crate::hash::sha256_hex(named.as_bytes())
        ));
        let cannot = |path: &Path, err: std::io::Error| {
            format!("`{}` cannot be kept closed: {err}", path.display())
        };
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&record)
            .map_err(|err| cannot(&record, err))?;
        lock.lock_shared().map_err(|err| cannot(&record, err))?;
        // Kept from here on, so that what is made below is removed also after an error.
        self.locks.push((record.clone(), lock));
        let mut made = read(&record).map_or_else(Default::default, |(_, made)| made);
        for entry in entries {
            let path = &entry.path;
            let Some(name) = path.file_name().and_then(OsStr::to_str) else {
                continue;
            };
            match std::fs::symlink_metadata(path) {
                Ok(_) => {}
                Err(err) if err.kind() == ErrorKind::NotFound => {
                    // Written down first: what is made and not known would stay for ever.
                    made.insert(name.to_owned(), entry.stand_in.text().map(str::to_owned));
                    write(&record, named, &made).map_err(|err| cannot(path, err))?;
                    match entry.stand_in.make(path) {
                        Ok(()) => {}
                        // Then the command cannot make it either.
                        Err(err) if closed_to_us(folder, &err) => continue,
                        Err(err) => return Err(cannot(path, err)),
                    }
                }
                Err(err) => return Err(cannot(path, err)),
            }
            no_link(path)?;
            if answers_to_other_case(folder, name) {
                return Err(format!(
                    "the file system of `{}` takes `{name}` in capitals for the same file, which \
                     the sandbox cannot keep closed",
                    folder.display()
                ));
            }
            there.push(path.clone());
        }
        Ok(())
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        if self.locks.is_empty() {
            return;
        }
        // Without the turn the stand-ins stay, and the next command removes them.
        let Ok(_turn) = lock_file(&self.records.join(".lock"), TURN_WAIT) else {
            return;
        };
        for (record, lock) in self.locks.drain(..) {
            // Also where a program that is just being started still has a copy of the handle.
            let _ = lock.unlock();
            drop(lock);
            clean(&record);
        }
    }
}

/// Clean up after processes that ended without doing so. The caller has the turn.
fn sweep(records: &Path) {
    let Ok(entries) = std::fs::read_dir(records) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension() == Some(OsStr::new(HELD)) {
            clean(&path);
        }
    }
}

/// Remove the stand-ins of `record`, and the record, when no command relies on them. What
/// somebody has put something into stays.
fn clean(record: &Path) {
    let Ok(lock) = OpenOptions::new().read(true).write(true).open(record) else {
        return;
    };
    if lock.try_lock().is_err() {
        return;
    }
    if let Some((folder, made)) = read(record)
        // A folder that became a link meanwhile is another folder.
        && crate::paths::canonicalize(&folder).is_ok_and(|real| real == folder)
    {
        for (name, text) in made {
            let path = folder.join(name);
            match text {
                None => drop(std::fs::remove_dir(&path)),
                Some(text) => {
                    let ours = std::fs::symlink_metadata(&path).is_ok_and(|meta| {
                        meta.is_file() && usize::try_from(meta.len()) == Ok(text.len())
                    }) && std::fs::read_to_string(&path).is_ok_and(|is| is == text);
                    if ours {
                        drop(std::fs::remove_file(&path));
                    }
                }
            }
        }
    }
    drop(std::fs::remove_file(record.with_extension("json")));
    // Windows removes no file that is open.
    drop(lock);
    drop(std::fs::remove_file(record));
}

/// The folder of the record beside a lock file and what was made in it, with the text of each
/// file.
fn read(record: &Path) -> Option<(PathBuf, BTreeMap<String, Option<String>>)> {
    let text = std::fs::read_to_string(record.with_extension("json")).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let made = value["made"]
        .as_object()?
        .iter()
        // Nothing but an entry of the folder itself.
        .filter(|(name, _)| Path::new(name).file_name() == Some(OsStr::new(name)))
        .map(|(name, text)| (name.clone(), text.as_str().map(str::to_owned)))
        .collect();
    Some((PathBuf::from(value["folder"].as_str()?), made))
}

fn write(
    record: &Path,
    folder: &str,
    made: &BTreeMap<String, Option<String>>,
) -> std::io::Result<()> {
    let text = json!({ "folder": folder, "made": made }).to_string();
    let staged = record.with_extension("new");
    std::fs::write(&staged, text)?;
    std::fs::rename(&staged, record.with_extension("json"))
}

impl StandIn {
    fn text(self) -> Option<&'static str> {
        match self {
            Self::Folder => None,
            Self::File(text) => Some(text),
        }
    }

    fn make(self, path: &Path) -> std::io::Result<()> {
        let made = match self {
            Self::Folder => std::fs::create_dir(path),
            Self::File(text) => OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .and_then(|mut file| file.write_all(text.as_bytes())),
        };
        match made {
            // Somebody else was first; what is there is protected.
            Err(err) if err.kind() == ErrorKind::AlreadyExists => Ok(()),
            made => made,
        }
    }
}

/// Bubblewrap closes only what a link leads to, and a command could point it elsewhere.
fn no_link(path: &Path) -> Result<(), String> {
    if path.is_symlink() {
        return Err(format!(
            "`{}` is a symbolic link, which a command could point anywhere; put what it points \
             to in its place, or remove it",
            path.display()
        ));
    }
    Ok(())
}

/// Whether nothing this user runs can make a file in `folder`. An owner could change the mode.
fn closed_to_us(folder: &Path, err: &std::io::Error) -> bool {
    match err.kind() {
        ErrorKind::ReadOnlyFilesystem => true,
        ErrorKind::PermissionDenied => {
            std::fs::metadata(folder).is_ok_and(|meta| !crate::scratch::is_own(&meta))
        }
        _ => false,
    }
}

/// Whether `name` in `folder` is also found in the other case: bubblewrap closes one spelling.
/// Windows compares names itself.
fn answers_to_other_case(folder: &Path, name: &str) -> bool {
    if cfg!(windows) {
        return false;
    }
    let other: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() {
                c.to_ascii_uppercase()
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect();
    let id = |path: &Path| same_file_id(&std::fs::symlink_metadata(path).ok()?);
    id(&folder.join(other)).is_some_and(|other| Some(other) == id(&folder.join(name)))
}

#[cfg(unix)]
fn same_file_id(meta: &std::fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt as _;
    Some((meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
fn same_file_id(_meta: &std::fs::Metadata) -> Option<(u64, u64)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TestDir;

    fn wanted(folder: &Path) -> Vec<Wanted> {
        [
            (".vscode", StandIn::Folder),
            ("commondir", StandIn::File(".\n")),
        ]
        .map(|(name, stand_in)| Wanted {
            path: folder.join(name),
            stand_in,
        })
        .into()
    }

    /// Where a name has a second spelling the sandbox cannot close both.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_folder_that_ignores_the_case_is_refused() {
        let dir = TestDir::with_prefix("lumen-holds", "case");
        let folder = crate::paths::canonicalize(&dir).expect("canonical");
        let refused = hold(&folder.join("data"), &wanted(&folder)).expect_err("two spellings");
        assert!(refused.contains("in capitals"), "{refused}");
        assert!(!folder.join(".vscode").exists());
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_stand_in_lasts_as_long_as_the_last_command_that_relies_on_it() {
        let dir = TestDir::with_prefix("lumen-holds", "shared");
        let folder = crate::paths::canonicalize(&dir).expect("canonical");
        let (data, wanted) = (folder.join("data"), wanted(&folder));
        let (vscode, commondir) = (folder.join(".vscode"), folder.join("commondir"));
        let (first, there) = hold(&data, &wanted).expect("hold");
        assert_eq!(there, [vscode.clone(), commondir.clone()]);
        let (second, _) = hold(&data, &wanted).expect("hold again");
        drop(first);
        assert!(
            vscode.is_dir() && commondir.is_file(),
            "the second needs them"
        );
        drop(second);
        assert!(!vscode.exists() && !commondir.exists());

        // What was there, or has got something in it, is not Lumen's to remove.
        std::fs::create_dir(&vscode).expect("mkdir");
        let (held, _) = hold(&data, &wanted).expect("hold");
        std::fs::write(&commondir, "theirs").expect("write");
        drop(held);
        assert!(vscode.is_dir() && commondir.is_file());
        let left: Vec<_> = std::fs::read_dir(data.join(RECORDS))
            .expect("records")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(left, [".lock"]);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn stand_ins_of_a_process_that_died_are_removed_by_the_next_command() {
        let dir = TestDir::with_prefix("lumen-holds", "crash");
        let folder = crate::paths::canonicalize(&dir).expect("canonical");
        let (old, data) = (folder.join("old"), folder.join("data"));
        std::fs::create_dir_all(old.join(".cursor/full")).expect("mkdir");
        std::fs::create_dir(old.join(".vscode")).expect("mkdir");
        let (held, _) = hold(&data, &wanted(&folder)).expect("hold");
        let record = data.join(RECORDS).join("crashed.held");
        std::fs::write(&record, "").expect("lock");
        let made = BTreeMap::from([".vscode", ".cursor", "../data"].map(|n| (n.to_owned(), None)));
        write(&record, old.to_str().expect("text"), &made).expect("record");
        drop(hold(&data, &wanted(&folder)).expect("hold"));
        assert!(!old.join(".vscode").exists());
        assert!(old.join(".cursor/full").is_dir() && data.is_dir());
        assert!(!record.exists());
        drop(held);
    }
}
