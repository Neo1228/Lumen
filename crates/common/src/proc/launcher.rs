//! The Unix side of [`super`]: the launcher process and the copy it is started from.

use std::ffi::{OsStr, OsString};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, OnceLock};

use crate::proc::login_env;

const FLAG: &str = "__lumen-detach";
/// Asks a copy whether it runs.
const PROBE: &str = "__lumen-detach-probe";
/// Set on what is detached, to the launcher's path: also its `SSH_ASKPASS`.
const NO_PROMPT: &str = "LUMEN_NO_PROMPT";
/// What that askpass program answers.
const REFUSAL: &str = "LUMEN_NO_PROMPT_TEXT";
const FAILED: &str = "lumen: cannot start";

/// The program that drives, as it was when it started.
struct Driver {
    exe: PathBuf,
    identity: Option<(u64, u64, u64, i64)>,
}

static DRIVER: OnceLock<Driver> = OnceLock::new();
static COPY: OnceLock<Option<PathBuf>> = OnceLock::new();
/// Marks this driver's launch failures, which what it starts cannot know.
static TOKEN: LazyLock<String> = LazyLock::new(|| format!("{:032x}", rand::random::<u128>()));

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
        let identity = identity(&exe);
        let _ = DRIVER.set(Driver { exe, identity });
    }
    None
}

/// The launcher's path, `None` when commands start as they are.
pub(super) fn path() -> Option<PathBuf> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(stand_in) = STAND_IN.with_borrow(Clone::clone) {
        return Some(stand_in);
    }
    let driver = DRIVER.get()?;
    let copy = COPY.get_or_init(|| private_copy(driver)).as_ref()?;
    copy.is_file().then(|| copy.clone())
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

fn identity(path: &Path) -> Option<(u64, u64, u64, i64)> {
    use std::os::unix::fs::MetadataExt as _;
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.mtime() * 1_000_000_000 + meta.mtime_nsec();
    Some((meta.dev(), meta.ino(), meta.len(), modified))
}

/// A copy of the running program that only this user can write, checked to run. `None`, with
/// the reason said, when there is none: commands then start with the terminal.
#[expect(clippy::print_stderr, reason = "the driver has no log of its own here")]
fn private_copy(driver: &Driver) -> Option<PathBuf> {
    // A test build writes nothing into the home folder it was given in place of the real one;
    // a test of the copy names a home of its own.
    #[cfg(any(test, feature = "test-support"))]
    if crate::proc::home_dir().is_some_and(|home| is_stand_in_home(&home)) {
        return Some(driver.exe.clone());
    }
    match try_copy(driver) {
        Ok(copy) => Some(copy),
        Err(err) => {
            eprintln!("lumen: agents keep the terminal, no private launcher: {err}");
            None
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
fn is_stand_in_home(home: &Path) -> bool {
    home.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with("lumen-test-home-"))
}

fn try_copy(driver: &Driver) -> std::io::Result<PathBuf> {
    let home = crate::proc::home_dir().ok_or_else(|| std::io::Error::other("no home folder"))?;
    let folder = crate::scratch::CopyFolder::for_launcher(&home)?;
    let copy = folder.path().join("lumen-launcher");
    // Linux names the running image itself, whatever has happened to its path since.
    if cfg!(any(target_os = "linux", target_os = "android")) {
        std::fs::copy("/proc/self/exe", &copy)?;
    } else {
        std::fs::copy(&driver.exe, &copy)?;
        if driver.identity.is_none() || identity(&driver.exe) != driver.identity {
            return Err(std::io::Error::other(
                "the program was replaced while running",
            ));
        }
    }
    probe(&copy)?;
    crate::scratch::keep_launcher(folder);
    Ok(copy)
}

fn probe(copy: &Path) -> std::io::Result<()> {
    let mut tries = 0;
    let status = loop {
        match login_env::system_command(copy).arg(PROBE).status() {
            // A child forked on another thread may hold the file open for writing an instant.
            Err(err) if err.kind() == std::io::ErrorKind::ExecutableFileBusy && tries < 50 => {
                tries += 1;
                std::thread::yield_now();
            }
            other => break other?,
        }
    };
    status
        .success()
        .then_some(())
        .ok_or_else(|| std::io::Error::other("the copy does not run"))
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
