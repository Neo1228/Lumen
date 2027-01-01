//! The Unix side of [`super`]: the launcher process and the copy it is started from.

use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek as _, SeekFrom, Write as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use sha2::{Digest as _, Sha256};

use crate::proc::login_env;

const FLAG: &str = "__lumen-detach";
/// Set on what is detached, to the launcher's path: also its `SSH_ASKPASS`.
const NO_PROMPT: &str = "LUMEN_NO_PROMPT";
/// What that askpass program answers.
const REFUSAL: &str = "LUMEN_NO_PROMPT_TEXT";
const FAILED: &str = "lumen: cannot start";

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
static PROBLEM: Mutex<Option<(String, bool)>> = Mutex::new(None);
/// Marks this driver's launch failures, which what it starts cannot know.
static TOKEN: LazyLock<String> = LazyLock::new(|| format!("{:032x}", rand::random::<u128>()));

const COPY: &str = "lumen-launcher";
const LOCK_WAIT: Duration = Duration::from_secs(60);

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
    if first.as_deref() == Some(OsStr::new(FLAG)) {
        return Some(become_command(args, refusal));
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
pub(super) fn path() -> Result<Option<PathBuf>, String> {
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
            .map_err(|err| err.to_string());
    }
    verified(driver).map(Some).map_err(|err| err.to_string())
}

#[cfg(any(test, feature = "test-support"))]
fn is_stand_in_home(home: &Path) -> bool {
    home.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with("lumen-test-home-"))
}

/// The copy, checked to be the program this process started as. Nothing is read when the file
/// is as it was at the last check.
fn verified(driver: &Driver) -> std::io::Result<PathBuf> {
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
        if digest(File::open(&ready.copy)?, None)? != ready.hash {
            return Err(std::io::Error::other(format!(
                "{} was changed since Lumen made it",
                ready.copy.display()
            )));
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
fn make(driver: &Driver) -> std::io::Result<Ready> {
    let mut image = driver
        .image
        .as_ref()
        .map_err(|err| std::io::Error::new(err.kind(), format!("cannot open Lumen: {err}")))?;
    let hash = match HASH.get() {
        Some(hash) => *hash,
        None => {
            image.seek(SeekFrom::Start(0))?;
            let hash = digest(image, None)?;
            *HASH.get_or_init(|| hash)
        }
    };
    let home = crate::proc::home_dir().ok_or_else(|| std::io::Error::other("no home folder"))?;
    let root = crate::scratch::launcher_root(&home);
    if let Some(cache) = root.parent() {
        std::fs::create_dir_all(cache)?;
    }
    crate::scratch::private_folder(&root)?;
    // Making and sweeping, one process at a time.
    let _making = crate::fslock::lock_file(&root.join(".lock"), LOCK_WAIT)?;
    let name = crate::hash::hex_encode(&hash);
    let held = OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join(format!("{name}.lock")))?;
    held.lock_shared()?;
    let folder = root.join(&name);
    crate::scratch::private_folder(&folder)?;
    let copy = folder.join(COPY);
    let there = stamp(&copy)
        .and_then(|_| File::open(&copy).ok())
        .and_then(|file| digest(file, None).ok());
    if there != Some(hash) {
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
        std::fs::rename(&new, &copy)?;
    }
    sweep(&root, &name);
    Ok(Ready {
        copy,
        hash,
        verified: None,
        _held: held,
    })
}

/// Remove the copies of other builds that no process holds.
fn sweep(root: &Path, keep: &str) {
    let Ok(entries) = std::fs::read_dir(root) else {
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
        // Best effort: what stays is tried again by the next process.
        if free && std::fs::remove_dir_all(root.join(name)).is_ok() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Keep `why` for the interface, and say it where there is none.
#[expect(clippy::print_stderr, reason = "the command line has no other place")]
pub(super) fn report(why: &str, refused: bool) {
    let mut problem = PROBLEM.lock().unwrap_or_else(PoisonError::into_inner);
    let what = if refused {
        "not started"
    } else {
        "agents keep the terminal"
    };
    eprintln!("lumen: {what}, no verified launcher: {why}");
    *problem = Some((why.to_owned(), refused));
}

pub(super) fn take_problem() -> Option<(String, bool)> {
    PROBLEM
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
}

pub(super) fn arguments() -> [&'static str; 2] {
    [FLAG, TOKEN.as_str()]
}

pub(super) fn failure(code: Option<i32>, stderr: &str) -> Option<&str> {
    if code != Some(127) {
        return None;
    }
    let mark = format!("{FAILED} [{}] ", TOKEN.as_str());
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
