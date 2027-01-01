//! The Unix side of [`super`]: the launcher process and the copy it is started from.

use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read, Seek as _, SeekFrom, Write as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use sha2::{Digest as _, Sha256};

use super::{LauncherCause, LauncherProblem};
use crate::proc::login_env;

const FLAG: &str = "__lumen-detach";
/// Set on what is detached, to the launcher's path: also its `SSH_ASKPASS`.
const NO_PROMPT: &str = "LUMEN_NO_PROMPT";
/// What that askpass program answers.
const REFUSAL: &str = "LUMEN_NO_PROMPT_TEXT";
const FAILED: &str = "lumen: cannot start";
/// Starts a command inside a sandbox and says why when it cannot.
const EXEC: &str = "__lumen-exec";
/// Starts a command inside a sandbox with a network of its own, with Lumen's proxy in it.
#[cfg(target_os = "linux")]
pub(super) const PROXIED: &str = "__lumen-proxied";
/// Asks a copy whether it runs.
const PROBE: &str = "__lumen-detach-probe";

/// The program that drives, held open since it started: what is hashed is what is copied,
/// whatever happens to its path afterwards.
struct Driver {
    image: std::io::Result<File>,
}

/// The verified copy this process launches through. The lock keeps it from being swept.
struct Ready {
    copy: PathBuf,
    hash: Hash,
    verified: Option<Stamp>,
    _held: File,
}

type Hash = [u8; 32];
/// Device, inode, size, and the times of the last change of content and of the file.
type Stamp = (u64, u64, u64, i64, i64, i64, i64);

static DRIVER: OnceLock<Driver> = OnceLock::new();
/// The hash of the program as it started, and the only one a copy may have.
static HASH: OnceLock<Hash> = OnceLock::new();
static READY: Mutex<Option<Ready>> = Mutex::new(None);
static PROBLEM: Mutex<Option<LauncherProblem>> = Mutex::new(None);
/// Marks this driver's launch failures, which what it starts cannot know.
static TOKEN: LazyLock<String> = LazyLock::new(|| format!("{:032x}", rand::random::<u128>()));

const COPY: &str = "lumen-launcher";
/// Longer than another process takes to write the copy.
const LOCK_WAIT: Duration = Duration::from_secs(20);

fn lock_wait() -> Duration {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(millis) = login_env::var("LUMEN_TEST_LOCK_WAIT_MS")
        .ok()
        .and_then(|text| text.parse().ok())
    {
        return Duration::from_millis(millis);
    }
    LOCK_WAIT
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static STAND_IN: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

#[cfg(any(test, feature = "test-support"))]
pub(super) fn use_for_tests(stand_in: Option<&Path>) {
    STAND_IN.set(stand_in.map(Path::to_path_buf));
}

pub(super) fn run(refusal: fn() -> String) -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    match first.as_deref().and_then(OsStr::to_str) {
        Some(FLAG) => return Some(become_command(args, refusal)),
        Some(EXEC) => return Some(report_exec(args)),
        #[cfg(target_os = "linux")]
        Some(PROXIED) => return Some(proxied(args)),
        Some(PROBE) => return Some(0),
        _ => {}
    }
    if let (Some(question), None) = (&first, args.next())
        && login_env::var_os(NO_PROMPT).is_some()
        && is_question(question)
    {
        return Some(refuse(&question.to_string_lossy()));
    }
    if let Ok(exe) = std::env::current_exe() {
        // Linux names the running image itself, whatever has happened to its path since.
        let image = if cfg!(any(target_os = "linux", target_os = "android")) {
            File::open("/proc/self/exe")
        } else {
            File::open(&exe)
        };
        let _ = DRIVER.set(Driver { image });
    }
    None
}

/// The launcher's path: `Ok(None)` in a program that has none, `Err` when there should be one
/// and none is verified.
pub(super) fn path() -> Result<Option<PathBuf>, Failure> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(stand_in) = STAND_IN.with_borrow(Clone::clone) {
        return Ok(Some(stand_in));
    }
    let Some(driver) = DRIVER.get() else {
        return Ok(None);
    };
    // A test build writes nothing into the home folder it was given in place of the real one;
    // a test of the copy names a home of its own.
    #[cfg(any(test, feature = "test-support"))]
    if crate::proc::home_dir().is_some_and(|home| is_stand_in_home(&home)) {
        return std::env::current_exe()
            .map(Some)
            .map_err(|err| Failure::folder(Path::new("lumen"), &err));
    }
    verified(driver).map(Some)
}

#[cfg(any(test, feature = "test-support"))]
fn is_stand_in_home(home: &Path) -> bool {
    home.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with("lumen-test-home-"))
}

/// The copy, checked to be the program this process started as. Nothing is read when the file
/// is as it was at the last check.
fn verified(driver: &Driver) -> Result<PathBuf, Failure> {
    let mut slot = READY.lock().unwrap_or_else(PoisonError::into_inner);
    // One that was removed is made again; one that was changed is never launched.
    if slot
        .as_ref()
        .is_some_and(|ready| stamp(&ready.copy).is_none())
    {
        *slot = None;
    }
    let ready = match &mut *slot {
        Some(ready) => ready,
        None => slot.insert(make(driver)?),
    };
    let now = stamp(&ready.copy);
    if now.is_none() || now != ready.verified {
        let found = File::open(&ready.copy)
            .and_then(|file| digest(file, None))
            .map_err(|err| Failure::folder(&ready.copy, &err))?;
        if found != ready.hash {
            return Err(Failure {
                cause: LauncherCause::Changed,
                path: ready.copy.clone(),
                why: format!("{} was changed since Lumen made it", ready.copy.display()),
            });
        }
        ready.verified = now;
    }
    Ok(ready.copy.clone())
}

fn stamp(path: &Path) -> Option<Stamp> {
    use std::os::unix::fs::MetadataExt as _;
    let meta = std::fs::symlink_metadata(path).ok()?;
    meta.is_file().then(|| {
        (
            meta.dev(),
            meta.ino(),
            meta.len(),
            meta.mtime(),
            meta.mtime_nsec(),
            meta.ctime(),
            meta.ctime_nsec(),
        )
    })
}

fn digest(mut from: impl Read, mut into: Option<&mut File>) -> std::io::Result<Hash> {
    let mut hash = Sha256::new();
    let mut buffer = vec![0_u8; 1 << 16];
    loop {
        match from.read(&mut buffer) {
            Ok(0) => return Ok(hash.finalize().into()),
            Ok(read) => {
                hash.update(&buffer[..read]);
                if let Some(into) = into.as_deref_mut() {
                    into.write_all(&buffer[..read])?;
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(err) => return Err(err),
        }
    }
}

/// The one copy of this build, shared by its processes and written only when it is not there.
/// Copies of builds no process runs any more are removed.
fn make(driver: &Driver) -> Result<Ready, Failure> {
    let home = crate::proc::home_dir()
        .ok_or_else(|| Failure::folder(Path::new("~"), &"no home folder"))?;
    let root = crate::scratch::launcher_root(&home);
    let locks = crate::scratch::launcher_locks(&home);
    let in_root = |err: std::io::Error| Failure::folder(&root, &err);
    let mut image = driver
        .image
        .as_ref()
        .map_err(|err| Failure::folder(&root, &format!("cannot open Lumen: {err}")))?;
    let hash = match HASH.get() {
        Some(hash) => *hash,
        None => {
            image.seek(SeekFrom::Start(0)).map_err(in_root)?;
            let hash = digest(image, None).map_err(in_root)?;
            *HASH.get_or_init(|| hash)
        }
    };
    if let Some(cache) = root.parent() {
        std::fs::create_dir_all(cache).map_err(in_root)?;
    }
    crate::scratch::private_folder(&root).map_err(in_root)?;
    crate::scratch::private_folder(&locks).map_err(in_root)?;
    // Making and sweeping, one process at a time.
    let making = locks.join(".lock");
    let _making = crate::fslock::lock_file(&making, lock_wait())
        .map_err(|err| Failure::lock(&making, &err))?;
    let name = crate::hash::hex_encode(&hash);
    let lock = locks.join(format!("{name}.lock"));
    let held = shared_lock(&lock).map_err(|err| Failure::lock(&lock, &err))?;
    let folder = root.join(&name);
    let copy = folder.join(COPY);
    write_copy(image, &folder, &copy, hash).map_err(in_root)?;
    // A home mounted `noexec` holds a copy that hashes right and never starts.
    probe(&copy).map_err(|err| {
        Failure::folder(
            &root,
            &format!("the copy does not run ({err}): {}", copy.display()),
        )
    })?;
    sweep(&root, &locks, &name);
    // Builds from before the locks moved kept theirs beside the copies.
    sweep(&root, &root, &name);
    Ok(Ready {
        copy,
        hash,
        verified: None,
        _held: held,
    })
}

/// Take the shared lock on `path`, waiting no longer than for the exclusive ones.
fn shared_lock(path: &Path) -> std::io::Result<File> {
    let file = OpenOptions::new().create(true).append(true).open(path)?;
    let started = Instant::now();
    loop {
        match file.try_lock_shared() {
            Ok(()) => return Ok(file),
            Err(TryLockError::Error(err)) => return Err(err),
            Err(TryLockError::WouldBlock) if started.elapsed() < lock_wait() => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(TryLockError::WouldBlock) => return Err(std::io::ErrorKind::WouldBlock.into()),
        }
    }
}

fn write_copy(mut image: &File, folder: &Path, copy: &Path, hash: Hash) -> std::io::Result<()> {
    crate::scratch::private_folder(folder)?;
    let there = stamp(copy)
        .and_then(|_| File::open(copy).ok())
        .and_then(|file| digest(file, None).ok());
    if there == Some(hash) {
        return Ok(());
    }
    let new = folder.join(".new");
    let _ = std::fs::remove_file(&new);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o700)
        .open(&new)?;
    image.seek(SeekFrom::Start(0))?;
    if digest(image, Some(&mut file))? != hash {
        return Err(std::io::Error::other("Lumen was changed while running"));
    }
    drop(file);
    std::fs::rename(&new, copy)
}

fn probe(copy: &Path) -> std::io::Result<()> {
    let mut tries = 0;
    let status = loop {
        match login_env::system_command(copy).arg(PROBE).status() {
            // A child forked on another thread may hold the file open for writing an instant.
            Err(err) if err.kind() == std::io::ErrorKind::ExecutableFileBusy && tries < 200 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(5));
            }
            other => break other?,
        }
    };
    status
        .success()
        .then_some(())
        .ok_or_else(|| std::io::Error::other(format!("it ended with {status}")))
}

/// Remove the copies of other builds that no process holds, by their lock files in `locks`.
fn sweep(root: &Path, locks: &Path, keep: &str) {
    let Ok(entries) = std::fs::read_dir(locks) else {
        return;
    };
    for entry in entries.flatten() {
        let file = entry.file_name();
        let Some(name) = file.to_str().and_then(|file| file.strip_suffix(".lock")) else {
            continue;
        };
        if name.is_empty() || name == keep {
            continue;
        }
        let free = File::open(entry.path()).is_ok_and(|lock| lock.try_lock().is_ok());
        let copy = root.join(name);
        // Best effort: what stays is tried again by the next process.
        if free && (std::fs::remove_dir_all(&copy).is_ok() || !copy.exists()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Why there is no verified launcher.
#[derive(Debug)]
pub(super) struct Failure {
    cause: LauncherCause,
    /// What the remedy is about: the folder of the copies, the lock or the changed copy.
    path: PathBuf,
    why: String,
}

impl Failure {
    fn folder(path: &Path, why: &dyn std::fmt::Display) -> Self {
        Self {
            cause: LauncherCause::Folder,
            path: path.to_path_buf(),
            why: why.to_string(),
        }
    }

    fn lock(path: &Path, err: &std::io::Error) -> Self {
        if err.kind() != std::io::ErrorKind::WouldBlock {
            return Self::folder(path, err);
        }
        Self {
            cause: LauncherCause::Locked,
            path: path.to_path_buf(),
            why: format!("{} stayed locked by another process", path.display()),
        }
    }

    pub(super) fn problem(&self, refused: bool) -> LauncherProblem {
        LauncherProblem {
            cause: self.cause,
            path: self.path.clone(),
            why: self.why.clone(),
            refused,
        }
    }
}

/// Keep `problem` for the interface, and say it where there is none.
#[expect(clippy::print_stderr, reason = "the command line has no other place")]
pub(super) fn report(problem: LauncherProblem) {
    let what = if problem.refused {
        "not started"
    } else {
        "agents keep the terminal"
    };
    eprintln!("lumen: {what}, no verified launcher: {}", problem.why);
    *PROBLEM.lock().unwrap_or_else(PoisonError::into_inner) = Some(problem);
}

pub(super) fn take_problem() -> Option<LauncherProblem> {
    PROBLEM
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
}

/// The arguments of the launcher that starts a command inside a sandbox, and the token it says
/// its failure with. The token goes through a file in `tmpdir` that is gone before the command
/// runs, so that the command cannot know it: a command line or a variable would still be
/// readable on the sandbox helper.
pub(super) fn exec_arguments(tmpdir: &Path) -> std::io::Result<(Vec<OsString>, String)> {
    let token = format!("{:032x}", rand::random::<u128>());
    let file = tmpdir.join(format!(".lumen-exec-{:016x}", rand::random::<u64>()));
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&file)?
        .write_all(token.as_bytes())?;
    Ok((vec![EXEC.into(), file.into()], token))
}

#[expect(clippy::print_stderr, reason = "the only way a launcher can say why")]
fn report_exec(mut args: impl Iterator<Item = OsString>) -> i32 {
    let (Some(file), Some(program)) = (args.next(), args.next()) else {
        return 127;
    };
    let token = std::fs::read_to_string(&file)
        .ok()
        .filter(|_| std::fs::remove_file(&file).is_ok());
    let Some(token) = token else {
        return 127;
    };
    let err = login_env::system_command(&program).args(args).exec();
    eprintln!("{FAILED} [{token}] {}: {err}", program.to_string_lossy());
    127
}

#[cfg(target_os = "linux")]
#[expect(clippy::print_stderr, reason = "the only way a launcher can say why")]
fn proxied(args: impl Iterator<Item = OsString>) -> i32 {
    let err = crate::sandbox::handoff::become_command(args);
    eprintln!("{FAILED}: {err}");
    127
}

pub(super) fn arguments() -> [&'static str; 2] {
    [FLAG, TOKEN.as_str()]
}

pub(super) fn failure<'a>(
    code: Option<i32>,
    stderr: &'a str,
    token: Option<&str>,
) -> Option<&'a str> {
    if code != Some(127) {
        return None;
    }
    let mark = format!("{FAILED} [{}] ", token.unwrap_or(TOKEN.as_str()));
    stderr.lines().find_map(|line| line.strip_prefix(&mark))
}

/// What `ssh` and `git` hand their askpass program: a sentence that ends in a colon or a
/// question mark, which no subcommand of Lumen does.
fn is_question(argument: &OsStr) -> bool {
    let text = argument.to_string_lossy();
    let text = text.trim_end();
    text.contains(' ') && (text.ends_with(':') || text.ends_with('?'))
}

#[expect(clippy::print_stderr, reason = "the answer of an askpass program")]
fn refuse(question: &str) -> i32 {
    let text = login_env::var(REFUSAL).unwrap_or_else(|_| "{question}".to_owned());
    eprintln!("{}", text.replace("{question}", question.trim()));
    1
}

fn new_session() -> rustix::io::Result<()> {
    use rustix::process::{getpgid, getpgrp, getpid, getppid, setpgid, setsid};
    if getpgrp() == getpid() {
        // A group leader cannot start a session: step back into the starter's group.
        setpgid(None, Some(getpgid(getppid())?))?;
    }
    setsid().map(drop)
}

#[expect(clippy::print_stderr, reason = "the only way a launcher can say why")]
fn become_command(mut args: impl Iterator<Item = OsString>, refusal: fn() -> String) -> i32 {
    let (Some(token), Some(program)) = (args.next(), args.next()) else {
        return 127;
    };
    let token = token.to_string_lossy();
    let name = program.to_string_lossy().into_owned();
    if let Err(err) = new_session() {
        eprintln!("{FAILED} [{token}] {name} without a terminal: {err}");
        return 127;
    }
    let mut command = login_env::system_command(&program);
    command.args(args).env("GIT_TERMINAL_PROMPT", "0");
    if let Ok(exe) = std::env::current_exe() {
        // A person's own askpass program can still ask them; one an outer Lumen set cannot.
        let own = login_env::var_os("SSH_ASKPASS");
        if own.is_none() || own == login_env::var_os(NO_PROMPT) {
            command
                .env("SSH_ASKPASS", &exe)
                .env("SSH_ASKPASS_REQUIRE", "force")
                .env(REFUSAL, refusal());
        }
        command.env(NO_PROMPT, exe);
    }
    let err = command.exec();
    eprintln!("{FAILED} [{token}] {name}: {err}");
    127
}

#[expect(clippy::print_stderr, reason = "before any window or log")]
pub(super) fn restore_prompts() {
    let Some(launcher) = login_env::var_os(NO_PROMPT) else {
        return;
    };
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let mut command = login_env::system_command(exe);
    command.args(std::env::args_os().skip(1));
    for name in [NO_PROMPT, REFUSAL, "GIT_TERMINAL_PROMPT"] {
        command.env_remove(name);
    }
    if login_env::var_os("SSH_ASKPASS") == Some(launcher) {
        command
            .env_remove("SSH_ASKPASS")
            .env_remove("SSH_ASKPASS_REQUIRE");
    }
    let err = command.exec();
    eprintln!("lumen: could not restart without an agent's settings: {err}");
}
