//! The temporary folders a process keeps for as long as it runs, and their removal.
//!
//! Each is `<temporary folder>/lumen-<name>-<random>`, made by [`Folder::path`] at its first use.
//! Beside it lies `<folder>.lock`, which its process holds locked. That lock, not a process id,
//! says whether the owner still runs: ids are reused, and mean nothing to a process in another
//! container that shares the temporary folder. The lock file is not inside the folder because
//! the commands that work there may empty it.
//!
//! A program holds [`ProcessFolders`] while it runs, which removes its folders at the end;
//! [`sweep_in_background`] removes those of processes that ended without doing so (a crash, a
//! kill).

use std::fs::{File, Metadata};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// One of a process's temporary folders.
#[derive(Clone, Copy, Debug)]
pub enum Folder {
    /// Stands in for `$HOME` of model-run commands.
    CommandHome,
    /// The full output of long commands.
    CommandOutput,
    /// `TMPDIR` of confined commands.
    Sandbox,
    /// Secret files while their command runs.
    Secret,
}

impl Folder {
    const ALL: [Self; 4] = [
        Self::CommandHome,
        Self::CommandOutput,
        Self::Sandbox,
        Self::Secret,
    ];

    fn prefix(self) -> &'static str {
        match self {
            Self::CommandHome => "lumen-command-home-",
            Self::CommandOutput => "lumen-command-output-",
            Self::Sandbox => "lumen-sandbox-",
            Self::Secret => "lumen-secret-",
        }
    }

    /// This process's folder, which only this user can enter. The first call makes it and later
    /// ones return the same path; one that was removed or replaced meanwhile (a cleaner of the
    /// temporary folder, a command) is made anew under another name.
    ///
    /// # Errors
    /// No private folder can be made. What needs it must not run.
    pub fn path(self) -> io::Result<PathBuf> {
        let mut state = state();
        let slot = &mut state.kept[self as usize];
        if let Some(kept) = slot.as_ref().filter(|kept| kept.stands()) {
            return Ok(kept.dir.clone());
        }
        if let Some(lost) = slot.take() {
            remove(&lost.dir, lost.lock);
        }
        let kept = make_in(&std::env::temp_dir(), self)?;
        Ok(slot.insert(kept).dir.clone())
    }

    /// The folder when this process has made it.
    #[must_use]
    pub fn made(self) -> Option<PathBuf> {
        let state = state();
        let kept = state.kept[self as usize].as_ref()?;
        kept.stands().then(|| kept.dir.clone())
    }
}

/// A folder of this process and the lock that says it is in use.
#[derive(Debug)]
struct Kept {
    dir: PathBuf,
    identity: (u64, u64),
    lock: File,
}

impl Kept {
    /// Whether the path still names the folder this process made.
    fn stands(&self) -> bool {
        std::fs::symlink_metadata(&self.dir).is_ok_and(|meta| {
            is_own_folder(&meta) && is_private(&meta) && identity(&meta) == self.identity
        })
    }
}

struct State {
    holders: usize,
    #[cfg(unix)]
    launcher: Option<CopyFolder>,
    kept: [Option<Kept>; Folder::ALL.len()],
}

fn state() -> MutexGuard<'static, State> {
    static STATE: Mutex<State> = Mutex::new(State {
        holders: 0,
        #[cfg(unix)]
        launcher: None,
        kept: [const { None }; Folder::ALL.len()],
    });
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The folder of Lumen's data folder that holds the checked copies of plugins. No command an
/// agent runs may reach it ([`Policy`](crate::sandbox::Policy)).
pub const PLUGIN_COPIES: &str = "plugin-copies";
const COPY_PREFIX: &str = "lumen-plugin-";

/// A private folder in [`PLUGIN_COPIES`], removed when dropped. One that a crash left is removed
/// when the next one is made.
#[derive(Debug)]
pub struct CopyFolder(Option<Kept>);

impl CopyFolder {
    /// # Errors
    /// No private folder can be made in `data_dir`.
    pub fn make(data_dir: &Path) -> io::Result<Self> {
        Self::make_under(data_dir.join(PLUGIN_COPIES))
    }

    /// The folder in `home` that holds the copy Lumen starts agents through. No confined
    /// command can write there: a workspace that holds the home folder is refused.
    ///
    /// # Errors
    /// No private folder can be made there.
    #[cfg(unix)]
    pub(crate) fn for_launcher(home: &Path) -> io::Result<Self> {
        let cache = home.join(".cache");
        std::fs::create_dir_all(&cache)?;
        Self::make_under(cache.join("lumen-launcher"))
    }

    fn make_under(root: PathBuf) -> io::Result<Self> {
        match create_folder(&root) {
            Err(err) if err.kind() != io::ErrorKind::AlreadyExists => return Err(err),
            _ => {}
        }
        let meta = std::fs::symlink_metadata(&root)?;
        if !is_own_folder(&meta) || !is_private(&meta) {
            return Err(io::Error::other(format!(
                "{} is not a private folder",
                root.display()
            )));
        }
        sweep_in(&root);
        Ok(Self(Some(make_named(&root, COPY_PREFIX)?)))
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        self.0.as_ref().map_or(Path::new(""), |kept| &kept.dir)
    }
}

impl Drop for CopyFolder {
    fn drop(&mut self) {
        if let Some(kept) = self.0.take() {
            remove(&kept.dir, kept.lock);
        }
    }
}

/// Removes this process's temporary folders when the last holder is dropped, also after a panic.
#[derive(Debug)]
#[must_use = "the folders are removed when this is dropped"]
pub struct ProcessFolders(());

impl ProcessFolders {
    /// Keep the folders until the returned value is dropped.
    pub fn hold() -> Self {
        state().holders += 1;
        Self(())
    }
}

impl Drop for ProcessFolders {
    fn drop(&mut self) {
        let mut state = state();
        state.holders -= 1;
        if state.holders > 0 {
            return;
        }
        remove_kept(&mut state);
    }
}

/// Keep the launcher's copy until this process's folders are removed.
#[cfg(unix)]
pub(crate) fn keep_launcher(folder: CopyFolder) {
    state().launcher = Some(folder);
}

fn remove_kept(state: &mut State) {
    #[cfg(unix)]
    {
        state.launcher = None;
    }
    for kept in state.kept.iter_mut().filter_map(Option::take) {
        remove(&kept.dir, kept.lock);
    }
}

/// Remove this process's folders now, whoever holds them. For an end that skips the holders;
/// a later [`Folder::path`] makes a new one.
pub fn remove_own() {
    remove_kept(&mut state());
}

/// `std::process::exit` that removes this process's folders first.
pub fn exit(code: i32) -> ! {
    let mut state = state();
    remove_kept(&mut state);
    // Still locked, so that no other thread makes a folder in the last moment.
    std::process::exit(code)
}

/// Remove the folders of processes that no longer run, on a thread of its own. Every entry point
/// that keeps running calls this once.
pub fn sweep_in_background() {
    let _ = std::thread::Builder::new()
        .name("lumen-scratch-sweep".to_owned())
        .spawn(|| sweep_in(&std::env::temp_dir()));
}

fn sweep_in(temp: &Path) {
    let Ok(entries) = std::fs::read_dir(temp) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if let Some(folder) = name.to_str().and_then(folder_of_lock)
            && let Some(lock) = take_free_lock(&entry.path())
        {
            remove(&temp.join(folder), lock);
        }
    }
}

/// Random bytes in a folder's name, written as twice as many hex digits. Short, because a path
/// of a local socket in the folder may have about 100 bytes in all.
const RANDOM_BYTES: usize = 6;

const LOCK_SUFFIX: &str = ".lock";

fn lock_path(dir: &Path) -> PathBuf {
    let mut path = dir.as_os_str().to_owned();
    path.push(LOCK_SUFFIX);
    path.into()
}

/// The name of the folder whose lock file is called `name`; `None` for any name not made here.
fn folder_of_lock(name: &str) -> Option<&str> {
    let folder = name.strip_suffix(LOCK_SUFFIX)?;
    let random = Folder::ALL
        .iter()
        .map(|kind| kind.prefix())
        .chain([COPY_PREFIX])
        .find_map(|prefix| folder.strip_prefix(prefix))?;
    let made_here = random.len() == 2 * RANDOM_BYTES
        && random
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    made_here.then_some(folder)
}

/// The lock of a process that ended. A file of another user, a link and a held lock are left.
fn take_free_lock(path: &Path) -> Option<File> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || !is_own(&meta) {
        return None;
    }
    let file = open_existing(path).ok()?;
    file.try_lock().ok()?;
    Some(file)
}

/// Remove `dir`, then its lock file, held until the end. When something in the folder cannot be
/// removed the lock file stays, so that a later sweep tries again.
fn remove(dir: &Path, lock: File) {
    let gone = match std::fs::symlink_metadata(dir) {
        // Follows no link, neither at `dir` nor below it.
        Ok(meta) => {
            is_own_folder(&meta) && {
                open_up(dir);
                std::fs::remove_dir_all(dir).is_ok()
            }
        }
        Err(err) => err.kind() == io::ErrorKind::NotFound,
    };
    if gone {
        let _ = std::fs::remove_file(lock_path(dir));
    }
    drop(lock);
}

/// Let the owner list and change every folder from `path` down, so that it can be removed.
pub fn open_up(path: &Path) {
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

fn make_in(temp: &Path, folder: Folder) -> io::Result<Kept> {
    make_named(temp, folder.prefix())
}

fn make_named(temp: &Path, prefix: &str) -> io::Result<Kept> {
    const ATTEMPTS: usize = 8;
    std::fs::create_dir_all(temp)?;
    let mut refused = io::Error::from(io::ErrorKind::AlreadyExists);
    for _ in 0..ATTEMPTS {
        let random = crate::random::hex(RANDOM_BYTES);
        match make(temp.join(format!("{prefix}{random}"))) {
            // The name is taken, or a sweep saw the lock file before it was locked.
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::AlreadyExists | io::ErrorKind::WouldBlock
                ) =>
            {
                refused = err;
            }
            made => return made,
        }
    }
    Err(refused)
}

/// Make the folder `dir` and its lock file; neither may exist.
fn make(dir: PathBuf) -> io::Result<Kept> {
    let lock_path = lock_path(&dir);
    let lock = create_file(&lock_path)?;
    let made = (|| {
        lock.try_lock()?;
        // A sweep that held the lock until just now has removed the file.
        if std::fs::symlink_metadata(&lock_path).is_err() {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        create_folder(&dir)?;
        std::fs::symlink_metadata(&dir)
    })();
    match made {
        Ok(meta) => Ok(Kept {
            identity: identity(&meta),
            dir,
            lock,
        }),
        Err(err) => {
            let _ = std::fs::remove_file(&lock_path);
            Err(err)
        }
    }
}

/// Make a folder only this user can enter, from its first moment on.
///
/// # Errors
/// It cannot be made, or anything, a link included, is already at `path`.
pub fn create_folder(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        std::fs::DirBuilder::new().mode(0o700).create(path)
    }
    #[cfg(not(unix))]
    std::fs::create_dir(path)
}

/// Make a file only this user can read, from its first moment on, and open it for writing.
///
/// # Errors
/// It cannot be made, or anything, a link included, is already at `path`.
pub fn create_file(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(path)
}

/// Overwrite the first `len` bytes of the file at `path` and remove it. A link put in its place
/// is removed, and what it names stays as it is.
pub fn wipe_file(path: &Path, len: usize) {
    if std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file())
        && let Ok(mut file) = open_existing(path)
    {
        let _ = file.write_all(&vec![0; len]);
    }
    let _ = std::fs::remove_file(path);
}

/// Open a file for reading when it is a regular one, links followed. Anything else is refused and
/// never waited for, as a pipe nobody writes to would be.
///
/// # Errors
/// The file cannot be opened, or is no regular file.
pub fn open_regular(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(rustix::fs::OFlags::NONBLOCK.bits().cast_signed());
    }
    let file = options.open(path)?;
    if file.metadata()?.is_file() {
        Ok(file)
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ))
    }
}

/// Open a file for writing without making, emptying or following anything.
fn open_existing(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(rustix::fs::OFlags::NOFOLLOW.bits().cast_signed());
    }
    options.open(path)
}

fn is_own_folder(meta: &Metadata) -> bool {
    meta.is_dir() && is_own(meta)
}

/// Whether this user owns the file. Windows keeps a temporary folder per user, and its access
/// list protects what is inside.
fn is_own(meta: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        meta.uid() == rustix::process::geteuid().as_raw()
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        true
    }
}

/// Whether only its owner can enter the folder, as [`create_folder`] makes it. A file system
/// may give a new folder the number of the one just removed, so the identity alone does not
/// tell a replaced folder from ours.
fn is_private(meta: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        meta.permissions().mode() & 0o077 == 0
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        true
    }
}

/// Tells a folder from a later one of the same name. Only Unix shares a temporary folder between
/// users, and only there does the standard library name a folder's identity.
fn identity(meta: &Metadata) -> (u64, u64) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        (meta.dev(), meta.ino())
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        (0, 0)
    }
}

#[cfg(test)]
mod tests;
