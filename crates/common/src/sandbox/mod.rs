//! The optional operating-system sandbox for shell commands an agent runs.
//!
//! [`Level`] is the user's choice. A command runs confined by macOS Seatbelt (`sandbox-exec`),
//! Linux bubblewrap or, where it is installed, Microsoft's `wxc-exec.exe`: helper programs, so
//! no `unsafe` code is needed. When the chosen level cannot be enforced, [`confine`] fails and
//! the command must not run: there is no unconfined fallback. [`Standing`] says what holds.
//!
//! What a confined command may do:
//!
//! * write only to the workspace, temporary folders and the folders the caller names;
//! * not read or write the credential folders and files of [`Policy::hidden`];
//! * at [`Level::Offline`], use no network unless the caller was granted it for this command,
//!   or only a [`Proxy`] that reaches named hosts;
//! * not change what git takes configuration and programs from in the repository, which run
//!   later outside the sandbox.

mod fetch;
mod filtered;
#[cfg(target_os = "linux")]
pub(crate) mod handoff;
mod holds;
pub(crate) mod inside;
mod linux;
mod macos;
mod outputs;
mod policy;
mod proxy;
#[cfg(target_os = "linux")]
mod seccomp;
mod settings;
mod standing;
#[cfg(test)]
mod tests;
mod tools;
mod windows;
mod worker;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::LazyLock;

pub use fetch::{Fetch, Fetched, Manager};
pub use filtered::unchanged_when_filtered;
pub use holds::Hold;
pub use linux::{bwrap, bwrap_args};
pub use macos::{profile, sbpl_quote};
pub use outputs::{RefusedWrite, make_allowed, may_open, refused_elsewhere, refused_writes};
pub use policy::Policy;
pub use proxy::Proxy;
pub use settings::{
    Options, has_choice, load_level, load_options, parse_hosts, save_level, save_options,
};
#[cfg(any(test, feature = "test-support"))]
pub use settings::{ScopedLevel, scoped_level, scoped_options};
pub use standing::{APPARMOR_FIX, Missing, Reach, Standing, WINDOWS_HELPER};
pub use tools::{Tool, Tools, confined};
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
    /// Microsoft's `wxc-exec.exe`, which passed Lumen's check.
    ProcessContainer,
    /// Nothing that can enforce a level, and why.
    Unavailable(Missing),
}

impl Support {
    /// Whether commands can run unasked here: no network is enforced and the files that would
    /// run code later can be kept closed.
    #[must_use]
    pub fn guards_later_run(self) -> bool {
        matches!(self, Self::Seatbelt | Self::Bubblewrap(_))
    }

    /// Whether a command without network can still be let through to named hosts.
    #[must_use]
    pub fn lists_hosts(self) -> bool {
        matches!(self, Self::Seatbelt | Self::Bubblewrap(_))
    }
}

/// The mechanism this system offers, probed once.
#[must_use]
pub fn support() -> Support {
    static SUPPORT: LazyLock<Support> = LazyLock::new(probe);
    *SUPPORT
}

/// Run the probe of [`support`] ahead of its first use, on a thread of its own: it starts a
/// program or two.
pub fn prepare() {
    std::thread::spawn(support);
}

/// [`Support::guards_later_run`] of this system.
#[must_use]
pub fn enforces_ask_to_leave() -> bool {
    support().guards_later_run()
}

/// [`Support::lists_hosts`] of this system.
#[must_use]
pub fn enforces_host_list() -> bool {
    support().lists_hosts()
}

fn probe() -> Support {
    if cfg!(target_os = "macos") {
        macos::probe()
    } else if cfg!(target_os = "linux") {
        linux::probe()
    } else if cfg!(windows) {
        windows::probe()
    } else {
        Support::Unavailable(Missing::NoMechanism)
    }
}

/// A program and arguments that run another command inside the sandbox.
#[derive(Debug)]
pub struct Confined {
    /// The sandbox helper to start.
    pub program: PathBuf,
    /// Its arguments, ending with the confined program and that program's arguments.
    pub args: Vec<OsString>,
    /// Keep it until the command has ended.
    pub hold: Hold,
}

/// Wrap `program args` so it runs under `policy`.
///
/// # Errors
///
/// The sandbox cannot be enforced; the command must not run.
pub fn confine(program: &OsStr, args: &[OsString], policy: &Policy) -> Result<Confined, String> {
    let mut confined = match support() {
        Support::Seatbelt => seatbelt(policy)?,
        Support::Bubblewrap(bwrap) => {
            let (hold, closed) = hold_closed(policy)?;
            let helper = linux::helper(bwrap, bwrap_args(policy, &closed));
            Confined {
                hold,
                ..helper.map_err(|why| refusal(&why))?
            }
        }
        Support::ProcessContainer => {
            let (mut hold, closed) = hold_closed(policy)?;
            let request = windows::request(program, args, policy, &closed);
            hold.request = Some(request.map_err(|why| refusal(&why))?);
            return Ok(Confined {
                program: PathBuf::from(WINDOWS_HELPER),
                args: Vec::new(),
                hold,
            });
        }
        Support::Unavailable(missing) => return Err(refusal(&missing.to_string())),
    };
    confined.hold.carries = true;
    confined.args.extend(inside::wrap(program, args));
    Ok(confined)
}

#[cfg(target_os = "macos")]
fn seatbelt(policy: &Policy) -> Result<Confined, String> {
    let (program, mut args) = inside::around(macos::SANDBOX_EXEC);
    args.extend(["-p".into(), profile(policy)?.into()]);
    Ok(Confined {
        program,
        args,
        hold: Hold::default(),
    })
}

#[cfg(not(target_os = "macos"))]
fn seatbelt(_policy: &Policy) -> Result<Confined, String> {
    Err(refusal("this system has no Seatbelt"))
}

/// Stand-ins for what `policy` keeps closed and is missing, and the paths to close.
fn hold_closed(policy: &Policy) -> Result<(Hold, Vec<PathBuf>), String> {
    holds::hold(&policy.data_dir, &linux::kept_closed(policy)).map_err(|why| refusal(&why))
}

/// Like [`confine`], for a command without network that reaches the hosts of `proxy`. The
/// command must be started with the returned input, when there is one.
///
/// # Errors
///
/// The sandbox cannot be enforced; the command must not run.
pub fn confine_through(
    proxy: &Proxy,
    program: &OsStr,
    args: &[OsString],
    policy: &mut Policy,
) -> Result<(Confined, Option<Stdio>), String> {
    #[cfg(target_os = "linux")]
    {
        let (input, launcher, mut all) = proxy.inside().map_err(|why| refusal(&why))?;
        all.push(program.to_owned());
        all.extend_from_slice(args);
        let confined = confine(launcher.as_os_str(), &all, policy)?;
        Ok((confined, Some(input)))
    }
    #[cfg(not(target_os = "linux"))]
    {
        policy.proxy = Some(proxy.port());
        // Set inside the sandbox, after whatever environment the caller gives the command.
        let mut all: Vec<OsString> = proxy.variables().into_iter().map(OsString::from).collect();
        all.push(program.to_owned());
        all.extend_from_slice(args);
        Ok((confine("/usr/bin/env".as_ref(), &all, policy)?, None))
    }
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
