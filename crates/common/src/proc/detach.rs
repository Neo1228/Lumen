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

/// What kind of remedy a missing launcher needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LauncherCause {
    /// The copy, or Lumen itself, was changed: a restart makes it right.
    Changed,
    /// Another process holds a lock on the copies.
    Locked,
    /// The folder of the copies cannot be written, or what is in it cannot run.
    Folder,
}

/// A launch that had no verified launcher.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LauncherProblem {
    pub cause: LauncherCause,
    /// The folder, lock or copy the remedy is about.
    pub path: std::path::PathBuf,
    pub why: String,
    /// Nothing was started for it: the sandbox is on.
    pub refused: bool,
}

impl LauncherProblem {
    /// The reason and the way out, for a task and a tool result.
    #[must_use]
    pub fn refusal(&self) -> String {
        let path = self.path.display();
        // The remedy comes first: a task keeps only the start of a long reason.
        let remedy = match self.cause {
            LauncherCause::Changed => "restart Lumen".to_owned(),
            LauncherCause::Locked => {
                format!("end the process that holds the lock, or remove the file {path}")
            }
            LauncherCause::Folder => format!(
                "free disk space and make the folder writable and executable, or change the \
                 command sandbox setting: {path}"
            ),
        };
        format!(
            "not started: the sandbox is on and Lumen has no verified launcher; {remedy} ({})",
            self.why
        )
    }
}

/// A command for inside a sandbox that says when its program cannot start, and the token by
/// which [`exec_failure`] knows that it was this launch that said so.
#[derive(Debug)]
pub struct ExecReporter {
    pub program: std::path::PathBuf,
    pub args: Vec<std::ffi::OsString>,
    pub token: String,
}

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
    if let Err(failure) = launcher::path() {
        return Err(refused(&failure));
    }
    Ok(())
}

#[cfg(unix)]
fn refused(failure: &launcher::Failure) -> String {
    let problem = failure.problem(true);
    let refusal = problem.refusal();
    launcher::report(problem);
    refusal
}

/// The launcher as the first command inside a sandbox, for `program args`: it leaves what the
/// launcher needs in `tmpdir`, which the sandbox can write. `None` in a program without a
/// launcher.
///
/// # Errors
/// There is no verified launcher, or `tmpdir` cannot be written; the reason.
pub fn exec_reporter(
    tmpdir: &std::path::Path,
    program: &OsStr,
    args: &[std::ffi::OsString],
) -> Result<Option<ExecReporter>, String> {
    #[cfg(unix)]
    match launcher::path() {
        Ok(Some(launcher_path)) => {
            let (mut all, token) =
                launcher::exec_arguments(tmpdir).map_err(|err| err.to_string())?;
            all.push(program.to_owned());
            all.extend_from_slice(args);
            return Ok(Some(ExecReporter {
                program: launcher_path,
                args: all,
                token,
            }));
        }
        Ok(None) => {}
        Err(failure) => return Err(refused(&failure)),
    }
    let _ = (tmpdir, program, args);
    Ok(None)
}

/// The launcher and the argument that has it start a command behind a proxy inside a sandbox.
///
/// # Errors
///
/// There is no verified launcher; the reason.
#[cfg(target_os = "linux")]
pub(crate) fn proxy_launcher() -> Result<(std::path::PathBuf, &'static str), String> {
    match launcher::path() {
        Ok(Some(path)) => Ok((path, launcher::PROXIED)),
        Ok(None) => Err("this program has no launcher to reach the proxy through".to_owned()),
        Err(failure) => Err(refused(&failure)),
    }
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
            Err(failure) => {
                let problem = failure.problem(confined);
                let refusal = problem.refusal();
                launcher::report(problem);
                return Err(refusal);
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
pub fn take_launcher_problem() -> Option<LauncherProblem> {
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
    static STAGED: std::cell::RefCell<Option<LauncherProblem>> =
        const { std::cell::RefCell::new(None) };
}

/// Have [`take_launcher_problem`] tell `problem` on this thread.
#[cfg(any(test, feature = "test-support"))]
pub fn stage_launcher_problem(problem: LauncherProblem) {
    STAGED.set(Some(problem));
}

/// Why the launcher could not start its command, from how it ended. The command's own exit
/// status 127 is not taken for it.
#[must_use]
pub fn launch_failure(code: Option<i32>, stderr: &str) -> Option<&str> {
    #[cfg(unix)]
    return launcher::failure(code, stderr, None);
    #[cfg(not(unix))]
    {
        let _ = (code, stderr);
        None
    }
}

/// [`launch_failure`] for the command an [`ExecReporter`] with `token` started.
#[must_use]
pub fn exec_failure<'a>(code: Option<i32>, stderr: &'a str, token: &str) -> Option<&'a str> {
    #[cfg(unix)]
    return launcher::failure(code, stderr, Some(token));
    #[cfg(not(unix))]
    {
        let _ = (code, stderr, token);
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
