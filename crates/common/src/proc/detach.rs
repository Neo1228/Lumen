//! Agents and the commands that run for them get no controlling terminal.
//!
//! They run in groups of their own, beside the command that drives them. One that asks for a
//! password on the terminal from there is stopped by the system and never answers. A session
//! of its own has no terminal, so the question fails at once.
//!
//! A new session is started by the process that is to have it, and the standard library can
//! do nothing between fork and exec without `unsafe`. So the program that drives starts a
//! copy of itself as a launcher, which leaves the session and becomes the command: the
//! process id, its start time and its children stay what the driver recorded.
//!
//! The launcher runs outside any sandbox, so it is never a file a confined command can
//! write: Lumen built and run inside a workspace would otherwise start what an agent left at
//! its own path. It is a private copy in the home folder, one per build, and it is launched
//! only while its content is that of the program as it started.

use std::ffi::OsStr;
use std::process::Command;

use super::command;

#[cfg(unix)]
#[path = "launcher.rs"]
mod launcher;

#[cfg(all(test, unix))]
#[path = "detach_tests.rs"]
mod tests;

/// Call first in `main` of a program that drives agents. `Some` is the exit code of a process
/// that was started as a launcher or an askpass program: exit with it and do nothing else.
/// `refusal` is what an askpass question is answered with, `{question}` standing for it.
/// Without this call, and on Windows, [`agent_command`] starts commands as they are.
#[must_use]
pub fn launcher_main(refusal: fn() -> String) -> Option<i32> {
    #[cfg(unix)]
    return launcher::run(refusal);
    #[cfg(not(unix))]
    {
        let _ = refusal;
        if let Ok(program) = std::env::current_exe() {
            let _ = PROGRAM.set(program);
        }
        None
    }
}

/// The running program, where [`launcher_main`] was called first.
#[cfg(not(unix))]
static PROGRAM: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// This program, to be started again as a helper of its own: on Unix the private copy, which no
/// confined command can write. Windows has no command sandbox, so a copy would protect nothing
/// there. `None` when [`launcher_main`] was not called or no copy can be made.
#[must_use]
pub fn own_program() -> Option<std::path::PathBuf> {
    #[cfg(unix)]
    return launcher::path().ok().flatten();
    #[cfg(not(unix))]
    PROGRAM.get().cloned()
}

/// A command for an agent, or for what runs for one: it has no terminal to ask on. Arguments,
/// environment and folder are set on the result as on any other command. Without a verified
/// launcher it starts as it is and the failure is reported: for what is confined, see
/// [`confined_command`].
#[must_use]
pub fn agent_command(program: impl AsRef<OsStr>) -> Command {
    let program = program.as_ref();
    through_launcher(program, false).unwrap_or_else(|_| command(program))
}

/// [`agent_command`] for what runs with the sandbox on, which never starts without the
/// launcher.
///
/// # Errors
/// There is no verified launcher; the reason.
pub fn confined_command(program: impl AsRef<OsStr>) -> Result<Command, String> {
    through_launcher(program.as_ref(), true)
}

/// Whether a confined agent may start: a program that has a launcher has a verified one.
///
/// # Errors
/// There is no verified launcher; the reason.
pub fn require_launcher() -> Result<(), String> {
    #[cfg(unix)]
    if let Err(why) = launcher::path() {
        launcher::report(&why, true);
        return Err(refusal_of(&why));
    }
    Ok(())
}

#[cfg(unix)]
fn refusal_of(why: &str) -> String {
    format!("not started: the sandbox is on and Lumen has no verified launcher: {why}")
}

fn through_launcher(program: &OsStr, confined: bool) -> Result<Command, String> {
    #[cfg(unix)]
    if can_start(program) {
        match launcher::path() {
            Ok(Some(launcher)) => {
                let mut command = command(launcher);
                command.args(launcher::arguments()).arg(program);
                return Ok(command);
            }
            Ok(None) => {}
            Err(why) => {
                launcher::report(&why, confined);
                return Err(refusal_of(&why));
            }
        }
    }
    let _ = confined;
    Ok(command(program))
}

/// Make the launcher ahead of the first launch, on a thread of its own. Call after
/// [`launcher_main`], once threads may be started.
pub fn prepare_launcher() {
    // A failure is reported by the launch that meets it.
    #[cfg(unix)]
    std::thread::spawn(|| launcher::path().is_ok());
}

/// The last reason a launch had no verified launcher, and whether it was refused for it, once:
/// for the interface.
#[must_use]
pub fn take_launcher_problem() -> Option<(String, bool)> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(problem) = STAGED.take() {
        return Some(problem);
    }
    #[cfg(unix)]
    return launcher::take_problem();
    #[cfg(not(unix))]
    None
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static STAGED: std::cell::Cell<Option<(String, bool)>> = const { std::cell::Cell::new(None) };
}

/// Have [`take_launcher_problem`] tell `problem` on this thread.
#[cfg(any(test, feature = "test-support"))]
pub fn stage_launcher_problem(why: &str, refused: bool) {
    STAGED.set(Some((why.to_owned(), refused)));
}

/// Why the launcher could not start its command, from how it ended. The command's own exit
/// status 127 is not taken for it.
#[must_use]
pub fn launch_failure(code: Option<i32>, stderr: &str) -> Option<&str> {
    #[cfg(unix)]
    return launcher::failure(code, stderr);
    #[cfg(not(unix))]
    {
        let _ = (code, stderr);
        None
    }
}

/// For a window that was started from what an agent ran: start it again without what the
/// launcher set, so that a person's `git` and `ssh` can ask them. Returns when there is
/// nothing to drop. Call before any thread is started.
pub fn restore_prompts() {
    #[cfg(unix)]
    launcher::restore_prompts();
}

/// Start what [`agent_command`] returns on this thread through `stand_in`.
#[cfg(all(unix, any(test, feature = "test-support")))]
pub fn use_launcher_for_tests(stand_in: Option<&std::path::Path>) {
    launcher::use_for_tests(stand_in);
}

/// Whether `program` is there. One that is not is left to fail where it is spawned. A path
/// relative to the command's folder is not known yet: the launcher reports it, see
/// [`launch_failure`].
#[cfg(unix)]
fn can_start(program: &OsStr) -> bool {
    let path = std::path::Path::new(program);
    if path.is_absolute() {
        super::is_program(path)
    } else if path.components().count() > 1 {
        true
    } else {
        program
            .to_str()
            .is_some_and(|name| super::find_program(name).is_some())
    }
}
