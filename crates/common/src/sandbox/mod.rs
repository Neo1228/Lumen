//! The optional operating-system sandbox for shell commands an agent runs.
//!
//! [`Level`] is the user's choice. A command runs confined by macOS Seatbelt (`sandbox-exec`) or
//! Linux bubblewrap, both helper programs, so no `unsafe` code is needed. When the chosen level
//! cannot be enforced, [`confine`] fails and the command must not run: there is no unconfined
//! fallback.
//!
//! What a confined command may do:
//!
//! * write only to the workspace, temporary folders and the folders the caller names;
//! * not read or write the credential folders and files of [`Policy::hidden`];
//! * at [`Level::Offline`], use no network unless the caller was granted it for this command,
//!   or on macOS only the loopback port of a [`Proxy`] that reaches named hosts;
//! * not change the repository's `.git/config` and `.git/hooks`, which run code later outside
//!   the sandbox.

mod linux;
mod macos;
mod policy;
mod proxy;
mod settings;
#[cfg(test)]
mod tests;
mod worker;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub use linux::{APPARMOR_BLOCKS_BWRAP, bwrap, bwrap_args};
pub use macos::{profile, sbpl_quote};
pub use policy::Policy;
pub use proxy::Proxy;
pub use settings::{Options, load_level, load_options, parse_hosts, save_level, save_options};
#[cfg(any(test, feature = "test-support"))]
pub use settings::{ScopedLevel, scoped_level, scoped_options};
pub use worker::confine_worker;

/// How far an agent's shell commands are confined.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    /// Commands run with the user's full access.
    #[default]
    Off,
    /// Writes limited to the workspace and temporary folders, credentials hidden.
    Workspace,
    /// [`Level::Workspace`] without network access unless granted for one command.
    Offline,
}

impl Level {
    /// Every level, from the least to the most restrictive.
    pub const ALL: [Self; 3] = [Self::Off, Self::Workspace, Self::Offline];

    /// The name stored in settings.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Workspace => "workspace",
            Self::Offline => "offline",
        }
    }

    /// The level named `id`.
    #[must_use]
    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.id() == id)
    }
}

/// What this system can enforce.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    /// macOS `sandbox-exec`.
    Seatbelt,
    /// Linux bubblewrap, at this path.
    Bubblewrap(&'static str),
    /// Nothing that can enforce a level; the text says why.
    Unavailable(&'static str),
}

/// The mechanism this system offers, probed once.
#[must_use]
pub fn support() -> Support {
    static SUPPORT: LazyLock<Support> = LazyLock::new(probe);
    *SUPPORT
}

/// Whether commands can run unasked here: no network is enforced and the files that would run
/// code later can be kept closed. Bubblewrap cannot keep a missing file or another spelling
/// of its name closed, so only Seatbelt does.
#[must_use]
pub fn enforces_ask_to_leave() -> bool {
    support() == Support::Seatbelt
}

/// Whether a command without network can still be let through to named hosts.
#[must_use]
pub fn enforces_host_list() -> bool {
    support() == Support::Seatbelt
}

fn probe() -> Support {
    if cfg!(target_os = "macos") {
        macos::probe()
    } else if cfg!(target_os = "linux") {
        linux::probe()
    } else if cfg!(windows) {
        Support::Unavailable("Lumen has no command sandbox for Windows")
    } else {
        Support::Unavailable("Lumen has no command sandbox for this operating system")
    }
}

/// A program and arguments that run another command inside the sandbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confined {
    /// The sandbox helper to start.
    pub program: PathBuf,
    /// Its arguments, ending with the confined program and that program's arguments.
    pub args: Vec<OsString>,
}

/// Wrap `program args` so it runs under `policy`.
///
/// # Errors
///
/// The sandbox cannot be enforced; the command must not run.
pub fn confine(program: &OsStr, args: &[OsString], policy: &Policy) -> Result<Confined, String> {
    let (helper, mut wrapped): (&str, Vec<OsString>) = match support() {
        Support::Seatbelt => (
            macos::SANDBOX_EXEC,
            vec!["-p".into(), profile(policy)?.into()],
        ),
        Support::Bubblewrap(bwrap) => (bwrap, bwrap_args(policy, |path| path.is_dir())),
        Support::Unavailable(reason) => return Err(refusal(reason)),
    };
    wrapped.push(program.to_owned());
    wrapped.extend_from_slice(args);
    Ok(Confined {
        program: PathBuf::from(helper),
        args: wrapped,
    })
}

/// Where this process keeps secret files while their command runs. A confined command reads at
/// most its own.
///
/// # Errors
///
/// No private folder can be made; the command must not run.
pub fn secret_root() -> Result<PathBuf, String> {
    private_folder(crate::scratch::Folder::Secret)
}

fn private_folder(folder: crate::scratch::Folder) -> Result<PathBuf, String> {
    folder
        .path()
        .map_err(|err| refusal(&format!("cannot create a private temporary folder: {err}")))
}

/// The message for a command that is refused because the sandbox cannot be enforced.
#[must_use]
pub fn refusal(reason: &str) -> String {
    format!(
        "the command sandbox is on but cannot be enforced, so the command did not run: {reason}. \
         The user can change it in Settings > Agents > Command sandbox."
    )
}

/// Why `program` did not start behind the sandbox helper, from how the helper ended. A helper
/// that cannot start it says so, and nothing else, before anything of the command ran.
#[must_use]
pub fn exec_failure(
    code: Option<i32>,
    stdout: &str,
    stderr: &str,
    program: &str,
) -> Option<String> {
    let said = stderr.trim();
    let said_by_helper = match code {
        Some(71) => said.strip_prefix(&format!("sandbox-exec: execvp() of '{program}' failed: ")),
        Some(1) => said.strip_prefix(&format!("bwrap: execvp {program}: ")),
        _ => None,
    };
    said_by_helper
        .filter(|reason| stdout.trim().is_empty() && !reason.contains('\n'))
        .map(str::to_owned)
}

/// `path` with symbolic links resolved as far as it exists.
fn resolved(path: &Path) -> PathBuf {
    let mut missing = Vec::new();
    let mut existing = path;
    loop {
        if let Ok(mut found) = crate::paths::canonicalize(existing) {
            found.extend(missing.iter().rev());
            return found;
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name);
                existing = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}
