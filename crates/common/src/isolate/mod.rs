//! A process of Lumen's own that works on data nobody vouches for: pictures and documents.
//!
//! A decoder can ask for more memory than there is, recurse until its stack ends or never
//! finish. None of that can be caught inside a process, so the work runs in a helper: this
//! program started again, which gets its input and gives its answer over pipes. The system
//! bounds what it may use ([`run_limited`]), it is confined where the system offers a sandbox,
//! and [`Isolated`] ends it at the deadline at the latest.

#[cfg(any(test, feature = "test-support"))]
pub mod for_tests;
mod limits;

use std::ffi::OsString;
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
/// Instead of the signal of an abort; what was written before says which kind.
#[cfg(unix)]
const EXIT_ABORT: i32 = 74;

/// A running helper. Dropping it ends it.
///
/// Ending never waits: a process that is stuck in the kernel outlives its kill, and the thread
/// that asked for the work has to go on. Another thread collects it.
pub struct Isolated {
    /// `None` once it was handed over to be collected.
    child: Option<Child>,
    status: Option<ExitStatus>,
    /// Dropped when the process is gone.
    held: Option<Box<dyn Send>>,
    #[cfg(windows)]
    memory: u64,
    #[cfg(windows)]
    over_memory: bool,
    #[cfg(windows)]
    job: Option<crate::proc::Containment>,
}

impl std::fmt::Debug for Isolated {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Isolated")
            .field("id", &self.id())
            .finish_non_exhaustive()
    }
}

impl Isolated {
    /// Start `program` with `flag` and the limits as arguments. `held` is dropped when the
    /// process is gone.
    ///
    /// # Errors
    /// It cannot be started, or cannot be held to the limits.
    pub fn start(
        program: &Path,
        flag: &str,
        limits: Limits,
        held: impl Send + 'static,
    ) -> io::Result<Self> {
        let [memory, time] = limits.arguments();
        #[allow(unused_mut, reason = "tests add to them")]
        let mut args: Vec<OsString> = vec![flag.into(), memory.into(), time.into()];
        #[cfg(any(test, feature = "test-support"))]
        args.extend(for_tests::arguments());
        let confined = crate::sandbox::confine_worker(program, &args);
        #[cfg(any(test, feature = "test-support"))]
        let confined = confined.filter(|_| !for_tests::is_off(for_tests::Layer::Sandbox));
        let mut command = match confined {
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
        #[allow(unused_mut, reason = "the job is added on Windows")]
        let mut helper = Self {
            child: Some(child),
            status: None,
            held: Some(Box::new(held)),
            #[cfg(windows)]
            memory: limits.memory,
            #[cfg(windows)]
            over_memory: false,
            #[cfg(windows)]
            job: None,
        };
        #[cfg(windows)]
        {
            helper.job = helper
                .child
                .as_ref()
                .and_then(|child| crate::proc::contain_within(child, limits.memory));
            if helper.job.is_none() {
                return Err(io::Error::other("the system refused a job for the helper"));
            }
        }
        Ok(helper)
    }

    #[must_use]
    pub fn id(&self) -> u32 {
        self.child.as_ref().map_or(0, Child::id)
    }

    /// The helper's input and output; once.
    pub fn take_pipes(&mut self) -> Option<(ChildStdin, ChildStdout)> {
        let child = self.child.as_mut()?;
        Some((child.stdin.take()?, child.stdout.take()?))
    }

    /// Look at it. Call this every [`WATCH_EVERY`]: on Windows it is what holds the helper to
    /// its memory.
    pub fn watch(&mut self) -> Watched {
        #[cfg(any(test, feature = "test-support"))]
        for_tests::count_look();
        if self.has_ended() {
            return Watched::Ended;
        }
        #[cfg(windows)]
        if let Some(child) = &self.child
            && is_over(limits::committed(child), self.memory)
        {
            // What has ended since has no memory to ask for.
            if self.has_ended() {
                return Watched::Ended;
            }
            self.over_memory = true;
            return Watched::OverMemory;
        }
        Watched::Runs
    }

    fn has_ended(&mut self) -> bool {
        if self.status.is_none()
            && let Some(child) = &mut self.child
        {
            self.status = child.try_wait().ok().flatten();
        }
        self.status.is_some()
    }

    /// End it, when it has not ended yet, and say how it did.
    #[must_use]
    pub fn end(mut self) -> Ending {
        let by_itself = self.has_ended();
        #[cfg(windows)]
        if self.over_memory {
            return Ending::Memory;
        }
        let (Some(status), Some(child), true) = (self.status, &mut self.child, by_itself) else {
            return Ending::Done;
        };
        let mut said = Vec::new();
        if let Some(stderr) = child.stderr.take() {
            let _ = stderr.take(4096).read_to_end(&mut said);
        }
        ending(status, &String::from_utf8_lossy(&said))
    }
}

impl Drop for Isolated {
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        let _ = child.kill();
        let held = self.held.take();
        #[cfg(windows)]
        let job = self.job.take();
        let _ = std::thread::Builder::new()
            .name("lumen-helper-end".into())
            .spawn(move || {
                #[cfg(any(test, feature = "test-support"))]
                for_tests::linger();
                let _ = child.wait();
                #[cfg(windows)]
                drop(job);
                drop(held);
            });
    }
}

/// How often a helper is looked at.
pub const WATCH_EVERY: Duration = Duration::from_millis(if cfg!(windows) { 1 } else { 5 });

/// Whether a process that uses `used` bytes is over `limit`. One that cannot be asked is.
#[cfg(any(windows, test))]
fn is_over(used: Option<u64>, limit: u64) -> bool {
    used.is_none_or(|used| used > limit)
}

/// Nothing of the user's environment reaches the helper, only where its libraries are.
///
/// macOS keeps freed blocks resident in a cache, where they would count against the limit of a
/// page with many pictures; the setting turns that off, as it does for Lumen itself.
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
    if cfg!(target_os = "macos") {
        command.env("MallocLargeCache", "0");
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

    #[test]
    fn a_helper_that_cannot_be_asked_is_over_its_memory() {
        assert!(is_over(None, 10) && is_over(Some(11), 10));
        assert!(!is_over(Some(10), 10));
    }

    #[test]
    fn the_helper_gets_nothing_of_the_environment_but_what_it_needs() {
        let mut command = crate::proc::command("x");
        command.env("SECRET", "1");
        bare_environment(&mut command);
        let given: Vec<_> = command
            .get_envs()
            .filter(|(_, value)| value.is_some())
            .collect();
        let given: Vec<_> = given
            .iter()
            .map(|(name, _)| name.to_string_lossy())
            .collect();
        let allowed = ["MallocLargeCache", LIBRARIES, "SystemRoot"];
        assert!(
            given.iter().all(|name| allowed.contains(&name.as_ref())),
            "{given:?}"
        );
        assert_eq!(
            given.contains(&"MallocLargeCache".into()),
            cfg!(target_os = "macos")
        );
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
                code(EXIT_ABORT),
                "memory allocation of 9 bytes",
                Ending::Memory,
            ),
            (code(EXIT_ABORT), abort, Ending::Stack),
            (code(EXIT_ABORT), "", Ending::Failed),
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
