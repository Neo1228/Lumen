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
//! its own path. It is a private copy in the home folder, made before the first launch.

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
    return launcher::path();
    #[cfg(not(unix))]
    PROGRAM.get().cloned()
}

/// A command for an agent, or for what runs for one: it has no terminal to ask on. Arguments,
/// environment and folder are set on the result as on any other command.
#[must_use]
pub fn agent_command(program: impl AsRef<OsStr>) -> Command {
    let program = program.as_ref();
    #[cfg(unix)]
    if can_start(program)
        && let Some(launcher) = launcher::path()
    {
        let mut command = command(launcher);
        command.args(launcher::arguments()).arg(program);
        return command;
    }
    command(program)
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
