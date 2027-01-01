//! Programs Lumen starts by itself over the files of a project: language servers, formatters and
//! the compiler check. They read configuration and load plugins from the project, which a
//! confined command may have written, so with the sandbox on they run in it as well, and only read
//! the project: what they may write there is in `outputs.rs`.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::trust::PendingTool;

use super::outputs::CARGO_TARGET;
use super::{Hold, Level, Policy, confine, load_level, refusal, secret_root};

/// Variables that name a cache, and the folder below the temporary one they are given in the
/// sandbox when the person set none: `gopls` and others stop where they cannot write theirs.
pub(super) const CACHES: [&str; 3] = ["GOCACHE", "GOPLSCACHE", "XDG_CACHE_HOME"];

/// Where such programs run, and how far they are confined there.
#[derive(Clone, Debug)]
pub struct Tools {
    pub(super) workspace: PathBuf,
    pub(super) data_dir: PathBuf,
    pub(super) level: Level,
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
        let (mut command, mut hold) = self.read_only(&command)?;
        hold.complete(&mut command);
        Ok(Tool {
            command,
            hold,
            confined: true,
        })
    }

    /// The name under which the person allows `program` to write something.
    #[must_use]
    pub fn name_of(program: &OsStr) -> String {
        let name = Path::new(program).file_name().unwrap_or(program);
        name.to_string_lossy().into_owned()
    }

    /// `command` with the project read-only but for its build folders and what the person allowed.
    fn read_only(&self, command: &Command) -> Result<(Command, Hold), String> {
        let mut outputs = super::outputs::build_folders(&self.workspace);
        // Cargo has a place to build in, or gets one that is not in the project.
        let builds = outputs.iter().any(|folder| folder.ends_with("target"))
            || crate::proc::login_env::var_os(CARGO_TARGET).is_some();
        let real = super::resolved(&self.workspace);
        let name = Self::name_of(command.get_program());
        let allowed = crate::trust::granted_writes(&self.data_dir, &self.workspace, &name);
        let there = |path: &PathBuf| super::may_open(&real, path) && path.exists();
        // Seatbelt opens a name; the others open what is there.
        let by_name = |path: &PathBuf| cfg!(target_os = "macos") && super::may_open(&real, path);
        outputs.extend(
            allowed
                .into_iter()
                .filter(|path| there(path) || by_name(path)),
        );
        let mut private = CACHES.to_vec();
        if !builds {
            private.push(CARGO_TARGET);
        }
        let cwd = None;
        let kind = Kind::Reads {
            outputs,
            private,
            cwd,
        };
        confined_as(command, &self.workspace, self.level, &self.data_dir, kind)
    }
}

/// What a confined program may write.
pub(super) enum Kind<'a> {
    /// The workspace, as a command of an agent. Each of the names that is not set is given a
    /// folder it may write.
    Works { caches: &'a [&'a str] },
    /// Only `outputs`. Each of the names in `private` is given a folder it may write, also where
    /// the person set one: that one is closed.
    Reads {
        outputs: Vec<PathBuf>,
        private: Vec<&'a str>,
        /// Where it starts when that is not the project.
        cwd: Option<PathBuf>,
    },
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
    confined_as(command, workspace, level, data_dir, Kind::Works { caches })
}

pub(super) fn confined_as(
    command: &Command,
    workspace: &Path,
    level: Level,
    data_dir: &Path,
    kind: Kind<'_>,
) -> Result<(Command, Hold), String> {
    let home = crate::host::home_dir().ok_or_else(|| refusal("the home folder is unknown"))?;
    let mut policy = Policy::new(workspace, &home, data_dir, &[], level != Level::Offline)?;
    policy.seal(&secret_root()?, None);
    let caches: Vec<&str> = match kind {
        Kind::Works { caches } => {
            let unset = |name: &&&str| crate::proc::login_env::var_os(name).is_none();
            caches.iter().filter(unset).copied().collect()
        }
        Kind::Reads {
            outputs,
            private,
            cwd,
        } => {
            policy.only_read_but(outputs);
            policy.cwd = cwd.unwrap_or(policy.cwd);
            private
        }
    };
    let args: Vec<OsString> = command.get_args().map(OsStr::to_owned).collect();
    let confined = confine(command.get_program(), &args, &policy)?;
    let mut around = crate::proc::command(confined.program);
    around.args(confined.args);
    for name in caches {
        around.env(name, policy.tmpdir.join("cache").join(name));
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
