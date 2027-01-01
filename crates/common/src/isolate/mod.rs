//! A process of Lumen's own that works on data nobody vouches for: pictures and documents.
//!
//! A decoder can ask for more memory than there is, recurse until its stack ends or never
//! finish. None of that can be caught inside a process, so the work runs in a helper: this
//! program started again, which gets its input and gives its answer over pipes. The system
//! bounds what it may use ([`run_limited`]), it is confined where the system offers a sandbox,
//! and [`Isolated`] ends it at the deadline at the latest.

mod limits;

use std::io::{self, Read as _};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::time::Duration;

pub use limits::run_limited;

/// What one helper may use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Bytes on top of what the program itself takes.
    pub memory: u64,
    /// Time from its start, and processor time.
    pub time: Duration,
}

impl Limits {
    fn arguments(self) -> [String; 2] {
        [self.memory.to_string(), self.time.as_millis().to_string()]
    }

    /// Limits from the arguments [`Isolated::start`] gives after the flag.
    #[must_use]
    pub fn from_arguments(mut args: impl Iterator<Item = String>) -> Option<Self> {
        let memory = args.next()?.parse().ok()?;
        let time = Duration::from_millis(args.next()?.parse().ok()?);
        Some(Self { memory, time })
    }
}

/// What [`Isolated::watch`] finds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Watched {
    Runs,
    Ended,
    /// It runs, with more memory than it may have. End it.
    OverMemory,
}

/// How a helper ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// By itself, or by [`Isolated::end`].
    Done,
    /// It needed more memory than its limit.
    Memory,
    /// It used up its time.
    Time,
    /// Its stack ran out.
    Stack,
    /// It failed in another way, or never started.
    Failed,
}

/// Exit codes of [`run_limited`].
const EXIT_MEMORY: i32 = 71;
const EXIT_TIME: i32 = 72;
const EXIT_FAILED: i32 = 73;

/// A running helper. Dropping it ends it.
#[derive(Debug)]
pub struct Isolated {
    child: Child,
    status: Option<ExitStatus>,
    #[cfg(windows)]
    memory: u64,
    #[cfg(windows)]
    over_memory: bool,
    #[cfg(windows)]
    _job: crate::proc::Containment,
}

impl Isolated {
    /// Start `program` with `flag` and the limits as arguments.
    ///
    /// # Errors
    /// It cannot be started, or cannot be held to the limits.
    pub fn start(program: &Path, flag: &str, limits: Limits) -> io::Result<Self> {
        let [memory, time] = limits.arguments();
        let args = [flag.into(), memory.into(), time.into()];
        let mut command = match crate::sandbox::confine_worker(program, &args) {
            Some(confined) => {
                let mut command = crate::proc::command(confined.program);
                command.args(confined.args);
                command
            }
            None => {
                let mut command = crate::proc::command(program);
                command.args(args);
                command
            }
        };
        bare_environment(&mut command);
        let child = crate::proc::spawn_group(
            command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped()),
        )?;
        Self::hold(child, limits)
    }

    #[cfg(not(windows))]
    #[expect(
        clippy::unnecessary_wraps,
        reason = "the job can be refused on Windows"
    )]
    fn hold(child: Child, _: Limits) -> io::Result<Self> {
        Ok(Self {
            child,
            status: None,
        })
    }

    #[cfg(windows)]
    fn hold(mut child: Child, limits: Limits) -> io::Result<Self> {
        let Some(job) = crate::proc::contain_within(&child, limits.memory) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("the system refused a job for the helper"));
        };
        Ok(Self {
            child,
            status: None,
            memory: limits.memory,
            over_memory: false,
            _job: job,
        })
    }

    #[must_use]
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// The helper's input and output; once.
    pub fn take_pipes(&mut self) -> Option<(ChildStdin, ChildStdout)> {
        Some((self.child.stdin.take()?, self.child.stdout.take()?))
    }

    /// Look at it. Call this every few milliseconds: on Windows it is what holds the helper to
    /// its memory.
    pub fn watch(&mut self) -> Watched {
        if self.status.is_none() {
            self.status = self.child.try_wait().ok().flatten();
        }
        #[cfg(windows)]
        if self.status.is_none() && limits::committed(&self.child) > self.memory {
            self.over_memory = true;
            return Watched::OverMemory;
        }
        if self.status.is_none() {
            Watched::Runs
        } else {
            Watched::Ended
        }
    }

    /// End it, when it has not ended yet, and say how it did.
    pub fn end(&mut self) -> Ending {
        let by_itself = self.status.is_some() || matches!(self.child.try_wait(), Ok(Some(_)));
        if !by_itself {
            let _ = self.child.kill();
        }
        let status = self.child.wait().ok();
        self.status = status;
        #[cfg(windows)]
        if self.over_memory {
            return Ending::Memory;
        }
        match status {
            Some(status) if by_itself => {
                let mut said = Vec::new();
                if let Some(stderr) = self.child.stderr.take() {
                    let _ = stderr.take(4096).read_to_end(&mut said);
                }
                ending(status, &String::from_utf8_lossy(&said))
            }
            _ => Ending::Done,
        }
    }
}

impl Drop for Isolated {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Nothing of the user's environment reaches the helper, only where its libraries are.
fn bare_environment(command: &mut Command) {
    command.env_clear();
    let kept: &[&str] = if cfg!(windows) {
        &["SystemRoot"]
    } else if cfg!(target_os = "macos") {
        &[]
    } else {
        &[LIBRARIES]
    };
    for name in kept {
        if let Some(value) = crate::proc::login_env::var_os(name) {
            command.env(name, value);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // CREATE_NO_WINDOW
        command.creation_flags(0x0800_0000);
    }
}

/// Where a Linux package that carries its own libraries names them.
pub(crate) const LIBRARIES: &str = "LD_LIBRARY_PATH";

/// What `status` means. `said` is what the Rust runtime wrote before it aborted; it is only
/// matched here and goes no further, because it could quote the data.
fn ending(status: ExitStatus, said: &str) -> Ending {
    // bubblewrap reports the signal that ended the helper as 128 and its number.
    let signal =
        signal(status).or_else(|| status.code().filter(|code| *code > 128).map(|c| c - 128));
    match status.code() {
        Some(0) => Ending::Done,
        Some(EXIT_MEMORY) => Ending::Memory,
        Some(EXIT_TIME) => Ending::Time,
        _ if said.contains("memory allocation of") => Ending::Memory,
        _ if said.contains("overflowed its stack") => Ending::Stack,
        _ if cfg!(windows) => Ending::Failed,
        _ => match signal {
            Some(SIGXCPU) => Ending::Time,
            // Not from here: the system's own answer to a shortage of memory.
            Some(SIGKILL) => Ending::Memory,
            _ => Ending::Failed,
        },
    }
}

const SIGKILL: i32 = 9;
const SIGXCPU: i32 = 24;

#[cfg(unix)]
fn signal(status: ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt as _;
    status.signal()
}

#[cfg(not(unix))]
fn signal(_: ExitStatus) -> Option<i32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_survive_the_command_line() {
        let limits = Limits {
            memory: 1 << 30,
            time: Duration::from_millis(1500),
        };
        assert_eq!(
            Limits::from_arguments(limits.arguments().into_iter()),
            Some(limits)
        );
        assert_eq!(Limits::from_arguments(std::iter::empty()), None);
    }

    #[cfg(unix)]
    #[test]
    fn an_end_is_named_after_its_limit() {
        use std::os::unix::process::ExitStatusExt as _;
        let code = |code: i32| ExitStatus::from_raw(code << 8);
        let signal = ExitStatus::from_raw;
        let abort = "\nthread 'x' has overflowed its stack\n";
        for (status, said, expected) in [
            (code(0), "", Ending::Done),
            (code(EXIT_MEMORY), "", Ending::Memory),
            (code(EXIT_TIME), "", Ending::Time),
            (
                signal(6),
                "memory allocation of 9 bytes failed",
                Ending::Memory,
            ),
            (signal(6), abort, Ending::Stack),
            (code(134), abort, Ending::Stack),
            (signal(SIGXCPU), "", Ending::Time),
            (code(128 + SIGXCPU), "", Ending::Time),
            (signal(SIGKILL), "", Ending::Memory),
            (code(1), "", Ending::Failed),
            (signal(11), "", Ending::Failed),
        ] {
            assert_eq!(ending(status, said), expected, "{status:?} {said}");
        }
    }
}
