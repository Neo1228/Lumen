//! Programs Lumen starts by itself over the files of a project: language servers, formatters and
//! the compiler check. They read configuration and load plugins from the project, which a
//! confined command may have written, so with the sandbox on they run in it as well.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::trust::PendingTool;

use super::{Hold, Level, Policy, confine, load_level, refusal, secret_root};

/// Variables that name a cache, and the folder below the temporary one they are given in the
/// sandbox when the person set none: `gopls` and others stop where they cannot write theirs.
const CACHES: [&str; 3] = ["GOCACHE", "GOPLSCACHE", "XDG_CACHE_HOME"];

/// Where such programs run, and how far they are confined there.
#[derive(Clone, Debug)]
pub struct Tools {
    workspace: PathBuf,
    data_dir: PathBuf,
    level: Level,
}

/// A program ready to start.
#[derive(Debug)]
pub struct Tool {
    /// The program, or the sandbox helper that starts it.
    pub command: Command,
    /// Keep it until the program has ended.
    pub hold: Hold,
    /// Whether it runs in the sandbox, where it cannot see Lumen's own process.
    pub confined: bool,
}

impl Tools {
    /// The programs of `workspace`, at the level chosen for `data_dir`.
    #[must_use]
    pub fn of(workspace: &Path, data_dir: &Path) -> Self {
        Self {
            workspace: workspace.to_path_buf(),
            data_dir: data_dir.to_path_buf(),
            level: load_level(data_dir),
        }
    }

    /// Why `program` of a command in this project may not start yet: it lies in the project and
    /// is not as the user trusted it. A name without a folder is looked up as the system does.
    ///
    /// # Errors
    ///
    /// The program cannot be read.
    pub fn pending(&self, program: &OsStr) -> Result<Option<PendingTool>, String> {
        if self.data_dir.as_os_str().is_empty() {
            return Ok(None);
        }
        let named = Path::new(program);
        let at = if named.components().count() > 1 {
            Some(self.workspace.join(named))
        } else {
            named.to_str().and_then(crate::proc::find_program)
        };
        match at {
            Some(at) => crate::trust::pending_tool(&self.data_dir, &self.workspace, &at),
            None => Ok(None),
        }
    }

    /// Without a sandbox, for tests of what the programs do.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn unconfined(workspace: &Path) -> Self {
        Self {
            workspace: workspace.to_path_buf(),
            data_dir: PathBuf::new(),
            level: Level::Off,
        }
    }

    /// `command`, its environment and folder set, as it is to be started. Its pipes are set
    /// afterwards.
    ///
    /// # Errors
    ///
    /// The program is the project's own and not trusted, or the sandbox is on and cannot be
    /// enforced; it must not run.
    pub fn prepare(&self, command: Command) -> Result<Tool, String> {
        if let Some(pending) = self.pending(command.get_program())? {
            return Err(format!(
                "`{}` lies in the project and was not started: you have not trusted it as it is now",
                pending.program.display()
            ));
        }
        if self.level == Level::Off {
            return Ok(Tool {
                command,
                hold: Hold::default(),
                confined: false,
            });
        }
        let (level, data_dir) = (self.level, &self.data_dir);
        let (mut command, mut hold) =
            confined(&command, &self.workspace, level, data_dir, &CACHES)?;
        hold.complete(&mut command);
        Ok(Tool {
            command,
            hold,
            confined: true,
        })
    }
}

/// `command`, with its environment and folder, behind the sandbox helper at `level`. Complete
/// the returned hold on it last before it starts. Each name of `caches` that is not set is given
/// a folder the command may write.
///
/// # Errors
///
/// The level cannot be enforced; the command must not run.
pub fn confined(
    command: &Command,
    workspace: &Path,
    level: Level,
    data_dir: &Path,
    caches: &[&str],
) -> Result<(Command, Hold), String> {
    let home = crate::host::home_dir().ok_or_else(|| refusal("the home folder is unknown"))?;
    let mut policy = Policy::new(workspace, &home, data_dir, &[], level != Level::Offline)?;
    policy.seal(&secret_root()?, None);
    let args: Vec<OsString> = command.get_args().map(OsStr::to_owned).collect();
    let confined = confine(command.get_program(), &args, &policy)?;
    let mut around = crate::proc::command(confined.program);
    around.args(confined.args);
    for name in caches {
        if crate::proc::login_env::var_os(name).is_none() {
            around.env(name, policy.tmpdir.join("cache").join(name));
        }
    }
    for (name, value) in command.get_envs() {
        match value {
            Some(value) => around.env(name, value),
            None => around.env_remove(name),
        };
    }
    if let Some(dir) = command.get_current_dir() {
        around.current_dir(dir);
    }
    around.env("TMPDIR", &policy.tmpdir);
    Ok((around, confined.hold))
}
