//! The terminal's environment as an overlay on this process's, so a Dock or launcher start opens
//! its window at once instead of waiting for the login shell.
//!
//! A desktop start calls [`begin`] on the main thread before any other thread exists. The login
//! shell is then asked on a worker. Until it answers, readers on the main thread get the process
//! environment with the usual install folders added to `PATH`, and readers on other threads wait
//! for the answer (bounded), so a background job never starts an agent CLI without the user's
//! keys. Without [`begin`] (terminal starts, the CLI, headless tools, tests) the overlay is empty
//! and nothing ever waits.
//!
//! Every variable read and every child process goes through this module: [`var_os`], [`var`],
//! [`vars_os`] and [`command`]. Clippy's `disallowed-methods` (see `clippy.toml`) keeps the
//! standard-library versions out of the workspace.

use std::collections::BTreeMap;
use std::env::VarError;
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, OnceLock, PoisonError};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use super::shell_env::{IMPORTED_VARS, SHELL_TIMEOUT, common_install_dirs, launch_environment};

/// Set in every child of a process that has the login shell's environment, so a Lumen started
/// by Lumen (a new window, the hook gate) does not ask the shell again.
pub const MARKER: &str = "LUMEN_LOGIN_ENVIRONMENT";

/// The longest any reader waits for the shell: both of its tries, plus slack for spawning.
const MAX_WAIT: Duration = Duration::from_secs(SHELL_TIMEOUT.as_secs() * 2 + 2);

type Changes = Arc<Vec<(String, OsString)>>;

enum Phase {
    /// No shell is being asked; the overlay holds these changes.
    Ready(Changes),
    /// The shell is being asked. Main-thread readers use `fallback` meanwhile.
    Pending { fallback: Changes },
}

struct Overlay {
    phase: Mutex<Phase>,
    answered: Condvar,
}

static OVERLAY: LazyLock<Overlay> = LazyLock::new(|| Overlay {
    phase: Mutex::new(Phase::Ready(Arc::new(Vec::new()))),
    answered: Condvar::new(),
});

/// The thread that called [`begin`]: the one running the window, which must never wait.
static MAIN: OnceLock<ThreadId> = OnceLock::new();
/// Bumped when the shell's answer arrives, so the window can look for tools and keys again.
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// The shell did not answer within its time limit.
static TIMED_OUT: AtomicBool = AtomicBool::new(false);
/// Called when the answer arrives (the window's wake).
static ON_READY: OnceLock<fn()> = OnceLock::new();

/// Whether the variable `name` can differ from the process's: `PATH`, the imported variables
/// and the marker.
fn overlaid(name: &OsStr) -> bool {
    name == "PATH" || name == MARKER || IMPORTED_VARS.iter().any(|known| name == *known)
}

fn process_var(name: &str) -> Option<OsString> {
    #[expect(
        clippy::disallowed_methods,
        reason = "the one place that reads the process environment"
    )]
    std::env::var_os(name)
}

fn install_dirs() -> Vec<PathBuf> {
    common_install_dirs(crate::host::home_dir().as_deref())
        .into_iter()
        .filter(|dir| dir.is_dir())
        .collect()
}

/// What the process gets on top of its own environment from `shell`'s answer.
fn changes_for(shell: Option<&BTreeMap<String, String>>) -> Vec<(String, OsString)> {
    let mut changes = launch_environment(shell, process_var, &install_dirs());
    if shell.is_some() {
        changes.push((MARKER.to_owned(), OsString::from("1")));
    }
    changes
}

/// Start asking the login shell for its environment, when this is a desktop start that lacks it.
/// Call once from the main thread before any other thread starts. Does nothing in a test build,
/// on Windows (desktop apps get the user's environment there), when the process already has the
/// environment (started from a terminal, or by a Lumen that had it) or when `stdin` is a terminal.
pub fn begin() {
    if cfg!(any(windows, test, feature = "test-support")) || MAIN.get().is_some() {
        return;
    }
    let _ = MAIN.set(std::thread::current().id());
    if process_var(MARKER).is_some() || std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        return;
    }
    if process_var("SHELL").is_none_or(|shell| shell.is_empty()) {
        set_ready(changes_for(None));
        return;
    }
    set_phase(Phase::Pending {
        fallback: Arc::new(changes_for(None)),
    });
    let spawned = std::thread::Builder::new()
        .name("lumen-login-env".to_owned())
        .spawn(|| {
            let started = Instant::now();
            // The shared answer: agent detection reads the same one.
            let answer = super::shell_env::shell_environment();
            if answer.is_none() && started.elapsed() >= SHELL_TIMEOUT {
                TIMED_OUT.store(true, Ordering::Release);
            }
            set_ready(changes_for(answer));
        });
    if spawned.is_err() {
        set_ready(changes_for(None));
    }
}

/// Call `wake` when the shell's answer arrives (the window's event-loop wake). Only the first
/// call counts.
pub fn on_ready(wake: fn()) {
    let _ = ON_READY.set(wake);
}

fn set_phase(phase: Phase) {
    *OVERLAY.phase.lock().unwrap_or_else(PoisonError::into_inner) = phase;
}

fn set_ready(changes: Vec<(String, OsString)>) {
    set_phase(Phase::Ready(Arc::new(changes)));
    GENERATION.fetch_add(1, Ordering::AcqRel);
    OVERLAY.answered.notify_all();
    if let Some(wake) = ON_READY.get() {
        wake();
    }
}

/// Changes each time the login shell's answer arrives: a reader that cached tools or keys from
/// the process environment looks again when it moves.
#[must_use]
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

/// The login shell did not answer within its time limit, so tools and keys only it sets are
/// missing.
#[must_use]
pub fn shell_timed_out() -> bool {
    TIMED_OUT.load(Ordering::Acquire)
}

/// Whether the shell is still being asked.
#[must_use]
pub fn pending() -> bool {
    matches!(
        *OVERLAY.phase.lock().unwrap_or_else(PoisonError::into_inner),
        Phase::Pending { .. }
    )
}

fn on_main_thread() -> bool {
    MAIN.get() == Some(&std::thread::current().id())
}

/// The variables to set on top of the process environment. Waits for the shell's answer on any
/// thread but the main one, at most [`MAX_WAIT`].
fn changes() -> Changes {
    let guard = OVERLAY.phase.lock().unwrap_or_else(PoisonError::into_inner);
    if let Phase::Pending { fallback } = &*guard
        && on_main_thread()
    {
        return Arc::clone(fallback);
    }
    let (guard, _) = OVERLAY
        .answered
        .wait_timeout_while(guard, MAX_WAIT, |phase| {
            matches!(phase, Phase::Pending { .. })
        })
        .unwrap_or_else(PoisonError::into_inner);
    match &*guard {
        Phase::Ready(changes) | Phase::Pending { fallback: changes } => Arc::clone(changes),
    }
}

/// `std::env::var_os` through the overlay.
#[must_use]
pub fn var_os(name: impl AsRef<OsStr>) -> Option<OsString> {
    let name = name.as_ref();
    if overlaid(name)
        && let Some((_, value)) = changes()
            .iter()
            .find(|(known, _)| OsStr::new(known) == name)
    {
        return Some(value.clone());
    }
    #[expect(
        clippy::disallowed_methods,
        reason = "the one place that reads the process environment"
    )]
    std::env::var_os(name)
}

/// `std::env::var` through the overlay.
///
/// # Errors
/// [`VarError::NotPresent`] when unset, [`VarError::NotUnicode`] when the value is not UTF-8.
pub fn var(name: impl AsRef<OsStr>) -> Result<String, VarError> {
    var_os(name)
        .ok_or(VarError::NotPresent)?
        .into_string()
        .map_err(VarError::NotUnicode)
}

/// `std::env::vars_os` through the overlay: the process environment with the overlay's values
/// replacing or adding to it.
#[must_use]
pub fn vars_os() -> std::vec::IntoIter<(OsString, OsString)> {
    #[expect(
        clippy::disallowed_methods,
        reason = "the one place that reads the process environment"
    )]
    let mut vars: Vec<(OsString, OsString)> = std::env::vars_os()
        .filter(|(name, _)| !withheld().iter().any(|own| name == own))
        .collect();
    for (name, value) in changes().iter() {
        match vars.iter_mut().find(|(known, _)| known == OsStr::new(name)) {
            Some(slot) => slot.1.clone_from(value),
            None => vars.push((OsString::from(name), value.clone())),
        }
    }
    vars.into_iter()
}

/// `std::env::vars` through the overlay. Entries that are not UTF-8 are left out (the standard
/// version panics on them).
#[must_use]
pub fn vars() -> std::vec::IntoIter<(String, String)> {
    vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .collect::<Vec<_>>()
        .into_iter()
}

/// Set by a macOS desktop start that turned off the allocator's large-block cache for itself
/// (`MallocLargeCache=0`, see `apps/lumen/src/main.rs` and the app bundle's `LSEnvironment`).
/// Both variables are Lumen's own tuning: children get the user's environment without them.
pub const MALLOC_TUNED: &str = "LUMEN_MALLOC_TUNED";
const OWN_TUNING: [&str; 2] = ["MallocLargeCache", MALLOC_TUNED];

/// The variables children must not inherit because Lumen set them for itself.
#[must_use]
pub fn withheld() -> &'static [&'static str] {
    tuning_for(process_var(MALLOC_TUNED).is_some())
}

fn tuning_for(tuned: bool) -> &'static [&'static str] {
    if tuned { &OWN_TUNING } else { &[] }
}

fn withhold(command: &mut Command) {
    withhold_names(command, withheld());
}

fn withhold_names(command: &mut Command, names: &[&str]) {
    for name in names {
        command.env_remove(name);
    }
}

/// Give `command` the overlay's variables. A later `env` or `env_clear` on it still wins.
pub fn apply(command: &mut Command) {
    withhold(command);
    for (name, value) in changes().iter() {
        command.env(name, value);
    }
}

/// The overlay's variables, for a process builder that is not a [`Command`] (a PTY's).
#[must_use]
pub fn overlay_vars() -> Vec<(String, OsString)> {
    changes().as_ref().clone()
}

#[cfg(any(test, feature = "test-support"))]
static COMMANDS: AtomicU64 = AtomicU64::new(0);

/// Test builds only: how many commands this process has made through [`command`] and
/// [`system_command`] so far, which is every child it can start but the login-shell probe. For
/// tests that hold a piece of work to a number of programs started.
#[cfg(any(test, feature = "test-support"))]
#[must_use]
pub fn commands_made_for_tests() -> u64 {
    COMMANDS.load(Ordering::Relaxed)
}

fn count_command() {
    #[cfg(any(test, feature = "test-support"))]
    COMMANDS.fetch_add(1, Ordering::Relaxed);
}

/// `Command::new(program)` with the overlay's variables, so the child sees what a terminal
/// would give it and `program` is looked up on the terminal's `PATH`.
#[must_use]
pub fn command(program: impl AsRef<OsStr>) -> Command {
    count_command();
    #[expect(
        clippy::disallowed_methods,
        reason = "the one constructor every child goes through"
    )]
    let mut command = Command::new(program);
    apply(&mut command);
    command
}

/// `Command::new(program)` for a system tool that needs nothing from the user's shell (`ps`,
/// `taskkill`, `kill`). It never waits for the shell's answer, so stopping a process tree is
/// never held up by a slow login shell.
#[must_use]
pub fn system_command(program: impl AsRef<OsStr>) -> Command {
    count_command();
    #[expect(
        clippy::disallowed_methods,
        reason = "system tools take the process environment"
    )]
    let mut command = Command::new(program);
    withhold(&mut command);
    command
}

/// The overlay is process-wide, so every step runs in one test, in order.
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, OsString)> {
        list.iter()
            .map(|(name, value)| ((*name).to_owned(), OsString::from(value)))
            .collect()
    }

    #[test]
    fn the_window_never_waits_and_background_readers_wait_for_the_shell() {
        // The overlay is the process's and this test changes it for good: in a process of its
        // own, so that no other test of `cargo test` starts programs with its `PATH`.
        if crate::testutil::rerun_with_env(
            module_path!(),
            "the_window_never_waits_and_background_readers_wait_for_the_shell",
            &[],
        ) {
            return;
        }
        // Nothing begun: no overlay, nothing waits.
        assert!(!pending());
        assert!(overlay_vars().is_empty());
        let before = generation();

        let _ = MAIN.set(std::thread::current().id());
        set_phase(Phase::Pending {
            fallback: Arc::new(pairs(&[("PATH", "/fallback")])),
        });
        assert!(pending());
        // The main thread reads the fallback at once.
        assert_eq!(var_os("PATH"), Some(OsString::from("/fallback")));

        let (sent, got) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            // A variable the shell cannot change is read without waiting.
            let unrelated = var_os("LUMEN_LOGIN_ENV_TEST_UNSET");
            sent.send(unrelated.is_none()).ok();
            let path = var_os("PATH");
            let key = var("OPENAI_API_KEY").ok();
            let command = command("tool");
            let given: Vec<(OsString, Option<OsString>)> = command
                .get_envs()
                .map(|(name, value)| (name.to_owned(), value.map(OsStr::to_owned)))
                .collect();
            (path, key, given)
        });
        assert_eq!(got.recv_timeout(Duration::from_secs(5)), Ok(true));
        // The reader is still waiting for the shell.
        std::thread::sleep(Duration::from_millis(50));
        assert!(!reader.is_finished());

        set_ready(pairs(&[
            ("PATH", "/shell:/fallback"),
            ("OPENAI_API_KEY", "from-shell"),
            (MARKER, "1"),
        ]));
        let (path, key, given) = reader.join().expect("reader");
        assert_eq!(path, Some(OsString::from("/shell:/fallback")));
        assert_eq!(key.as_deref(), Some("from-shell"));
        assert!(given.contains(&(OsString::from(MARKER), Some(OsString::from("1")))));
        assert_eq!(generation(), before + 1);
        assert!(!pending());

        // The whole environment: overlay values replace and add.
        let all: Vec<(OsString, OsString)> = vars_os().collect();
        let count = |name: &str| all.iter().filter(|(known, _)| known == name).count();
        assert_eq!(count("PATH"), 1);
        assert!(all.contains(&(
            OsString::from("OPENAI_API_KEY"),
            OsString::from("from-shell")
        )));
        assert!(vars().any(|(name, value)| name == "PATH" && value == "/shell:/fallback"));

        // A system tool never takes the overlay.
        let plain = system_command("ps");
        assert_eq!(plain.get_envs().count(), 0);
    }

    #[test]
    fn lumens_own_allocator_tuning_never_reaches_a_child() {
        assert!(
            tuning_for(false).is_empty(),
            "a user's own setting is passed on"
        );
        let mut child = system_command("tool");
        withhold_names(&mut child, tuning_for(true));
        let removed: Vec<(OsString, Option<OsString>)> = child
            .get_envs()
            .map(|(name, value)| (name.to_owned(), value.map(OsStr::to_owned)))
            .collect();
        assert!(removed.contains(&(OsString::from("MallocLargeCache"), None)));
        assert!(removed.contains(&(OsString::from(MALLOC_TUNED), None)));
    }
}
