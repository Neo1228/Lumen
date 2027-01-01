//! Agents and the commands that run for them get no controlling terminal.
//!
//! They run in groups of their own, beside the command that drives them. One that asks for a
//! password on the terminal from there is stopped by the system and never answers. A session
//! of its own has no terminal, so the question fails at once.
//!
//! A new session is started by the process that is to have it, and the standard library can
//! do nothing between fork and exec without `unsafe`. So the program that drives starts
//! itself as a launcher, which leaves the session and becomes the command: the process id,
//! its start time and its children stay what the driver recorded.

use std::ffi::OsStr;
use std::process::Command;

use super::command;

#[cfg(unix)]
mod unix {
    use std::ffi::{OsStr, OsString};
    use std::os::unix::process::CommandExt as _;
    use std::path::PathBuf;
    use std::sync::OnceLock;

    use crate::proc::login_env;

    pub(super) const FLAG: &str = "__lumen-detach";
    /// Set on what is detached: its `SSH_ASKPASS` is this program.
    const NO_PROMPT: &str = "LUMEN_NO_PROMPT";
    pub(super) static LAUNCHER: OnceLock<PathBuf> = OnceLock::new();

    pub(super) fn run() -> Option<i32> {
        let exe = std::env::current_exe().ok();
        let mut args = std::env::args_os().skip(1);
        let first = args.next();
        if first.as_deref() == Some(OsStr::new(FLAG)) {
            return Some(become_command(args, exe));
        }
        if let (Some(question), None) = (&first, args.next())
            && login_env::var_os(NO_PROMPT).is_some()
            && is_question(question)
        {
            return Some(refuse(&question.to_string_lossy()));
        }
        if let Some(exe) = exe {
            let _ = LAUNCHER.set(exe);
        }
        None
    }

    /// What `ssh` and `git` hand their askpass program: a sentence that ends in a colon or
    /// a question mark, which no subcommand of Lumen does.
    fn is_question(argument: &OsStr) -> bool {
        let text = argument.to_string_lossy();
        let text = text.trim_end();
        text.contains(' ') && (text.ends_with(':') || text.ends_with('?'))
    }

    #[expect(clippy::print_stderr, reason = "the answer of an askpass program")]
    fn refuse(question: &str) -> i32 {
        eprintln!(
            "lumen: an agent has no terminal, so nobody can answer this: {}\n\
             Use a key that ssh-agent holds, or a credential helper.",
            question.trim()
        );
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
    fn become_command(mut args: impl Iterator<Item = OsString>, exe: Option<PathBuf>) -> i32 {
        let Some(program) = args.next() else {
            return 127;
        };
        if let Err(err) = new_session() {
            eprintln!("lumen: cannot start without a terminal: {err}");
            return 127;
        }
        let mut command = login_env::system_command(&program);
        command.args(args).env("GIT_TERMINAL_PROMPT", "0");
        // A person's own askpass program can still ask them.
        if let Some(exe) = exe
            && login_env::var_os("SSH_ASKPASS").is_none()
        {
            command
                .env("SSH_ASKPASS", exe)
                .env("SSH_ASKPASS_REQUIRE", "force")
                .env(NO_PROMPT, "1");
        }
        let err = command.exec();
        eprintln!("lumen: cannot run {}: {err}", program.to_string_lossy());
        127
    }
}

/// Call first in `main` of a program that drives agents. `Some` is the exit code of a process
/// that was started as a launcher or an askpass program: exit with it and do nothing else.
/// Without this call, and on Windows, [`agent_command`] starts commands as they are.
#[must_use]
pub fn launcher_main() -> Option<i32> {
    #[cfg(unix)]
    return unix::run();
    #[cfg(not(unix))]
    None
}

/// A command for an agent, or for what runs for one: it has no terminal to ask on. Arguments,
/// environment and folder are set on the result as on any other command.
#[must_use]
pub fn agent_command(program: impl AsRef<OsStr>) -> Command {
    let program = program.as_ref();
    #[cfg(unix)]
    if let Some(launcher) = unix::LAUNCHER.get()
        && can_start(program)
    {
        let mut command = command(launcher);
        command.arg(unix::FLAG).arg(program);
        return command;
    }
    command(program)
}

/// Whether `program` is there. One that is not is left to fail where it is spawned, which
/// says so better than a launcher that started.
#[cfg(unix)]
fn can_start(program: &OsStr) -> bool {
    let path = std::path::Path::new(program);
    if path.is_absolute() {
        path.is_file()
    } else if path.components().count() > 1 {
        true
    } else {
        program
            .to_str()
            .is_some_and(|name| super::find_program(name).is_some())
    }
}
