//! The helper's own side: it gives up what it does not need before it reads any input.
//!
//! What the system enforces:
//!
//! * Linux: address space, processor time, no new files or sockets, no writes to files, no new
//!   processes.
//! * macOS: the same. The kernel holds a process to its address space for large allocations,
//!   counted from what is mapped already, but not for small ones: the allocator reserves the
//!   room for those when the program starts. The loop below watches the resident size for them, which
//!   leaves out what the system has compressed: there is no safe wrapper for the footprint.
//! * Windows: a job (see [`super::Isolated`]) limits physical memory, and the starting process
//!   watches what is committed. Files, network and processes are not restricted: the safe wrapper
//!   for jobs has neither a limit on committed memory nor one on processes.

use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};

#[cfg(unix)]
use super::EXIT_ABORT;
use super::{EXIT_FAILED, EXIT_MEMORY, EXIT_TIME, Limits, WATCH_EVERY};

/// Parsers recurse for nested input; the pages are only reserved, not used.
const STACK_BYTES: usize = 64 * 1024 * 1024;
/// The starting process ends the helper at the limit. This is for when that one is gone.
const TIME_GRACE: Duration = Duration::from_secs(2);

/// Take on `limits`, run `work` on a thread with a large stack, and return the exit code of
/// this process. Everything the helper opens must be open before.
#[must_use]
pub fn run_limited(limits: Limits, work: impl FnOnce() + Send + 'static) -> i32 {
    let started = Instant::now();
    // A panic message can quote the data.
    std::panic::set_hook(Box::new(|_| {}));
    let (start, limited) = sync_channel::<()>(1);
    let (finish, finished) = sync_channel(1);
    // While there is only this thread: to find the size the limit is lowered as far as it goes,
    // and another thread could not allocate then.
    #[cfg(unix)]
    let Ok(mapped) = mapped() else {
        return EXIT_FAILED;
    };
    #[cfg(not(unix))]
    let mapped = 0;
    // Before the limits: afterwards no thread can be started.
    let worker = std::thread::Builder::new()
        .name("lumen-helper".into())
        .stack_size(STACK_BYTES)
        .spawn(move || {
            if limited.recv().is_ok() {
                work();
                let _ = finish.send(());
            }
        });
    if worker.is_err()
        || apply(limits, mapped + STACK_BYTES as u64).is_err()
        || start.send(()).is_err()
    {
        return EXIT_FAILED;
    }
    loop {
        match finished.recv_timeout(WATCH_EVERY) {
            Ok(()) => return 0,
            Err(RecvTimeoutError::Disconnected) => return EXIT_FAILED,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if resident() > limits.memory {
            return EXIT_MEMORY;
        }
        if started.elapsed() > limits.time + TIME_GRACE {
            return EXIT_TIME;
        }
    }
}

/// `mapped` is the address space in use, the stack of the worker included.
#[cfg(unix)]
fn apply(limits: Limits, mapped: u64) -> std::io::Result<()> {
    use rustix::process::{Resource, Rlimit, setrlimit};
    let set = |resource, value: u64| {
        setrlimit(
            resource,
            Rlimit {
                current: Some(value),
                maximum: Some(value),
            },
        )
    };
    // An allocation that fails and a stack that runs out both abort. As a signal that would leave
    // a crash report of the system for each such document; as an exit it does not. What the
    // runtime wrote before still says which it was.
    #[cfg(any(test, feature = "test-support"))]
    let quiet = !super::for_tests::with_loud_abort();
    #[cfg(not(any(test, feature = "test-support")))]
    let quiet = true;
    signal_hook::flag::register_conditional_shutdown(
        signal_hook::consts::SIGABRT,
        EXIT_ABORT,
        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(quiet)),
    )?;
    set(Resource::Core, 0)?;
    set(Resource::Fsize, 0)?;
    set(Resource::Cpu, (limits.time + TIME_GRACE).as_secs().max(1))?;
    set(Resource::As, mapped.saturating_add(limits.memory))?;
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        rustix::thread::set_no_new_privs(true)?;
        // A core limit of 0 does not stop a handler that the system pipes dumps to.
        rustix::process::set_dumpable_behavior(rustix::process::DumpableBehavior::NotDumpable)?;
    }
    #[cfg(any(test, feature = "test-support"))]
    if super::for_tests::without_limits() {
        return Ok(());
    }
    // The pipes stay open; nothing else can be opened, neither a file nor a socket.
    set(Resource::Nofile, 0)?;
    set(Resource::Nproc, 0)?;
    Ok(())
}

#[cfg(not(unix))]
#[expect(clippy::unnecessary_wraps, reason = "Unix can refuse a limit")]
fn apply(_: Limits, _: u64) -> std::io::Result<()> {
    Ok(())
}

/// Bytes of address space in use.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn mapped() -> std::io::Result<u64> {
    let status = std::fs::read_to_string("/proc/self/status")?;
    status
        .lines()
        .find_map(|line| line.strip_prefix("VmSize:"))
        .and_then(|size| size.trim().strip_suffix("kB")?.trim().parse::<u64>().ok())
        .map(|kib| kib * 1024)
        .ok_or_else(|| std::io::Error::other("the size of this process is unknown"))
}

/// Bytes of address space in use, to 1 MiB: the least limit the kernel takes. It refuses one
/// below the present size, which on Apple silicon is some hundred GB of reserved space.
#[cfg(all(unix, not(any(target_os = "linux", target_os = "android"))))]
fn mapped() -> std::io::Result<u64> {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    let maximum = getrlimit(Resource::As).maximum;
    let taken = |current| {
        setrlimit(
            Resource::As,
            Rlimit {
                current: Some(current),
                maximum,
            },
        )
        .is_ok()
    };
    let (mut refused, mut accepted) = (0, maximum.unwrap_or(1 << 47).min(1 << 47));
    if !taken(accepted) {
        return Err(std::io::Error::other("the address space cannot be limited"));
    }
    while accepted - refused > 1 << 20 {
        let middle = u64::midpoint(refused, accepted);
        if taken(middle) {
            accepted = middle;
        } else {
            refused = middle;
        }
    }
    if taken(maximum.unwrap_or(1 << 47).min(1 << 47)) {
        Ok(accepted)
    } else {
        Err(std::io::Error::other("the address space cannot be limited"))
    }
}

/// The most memory this process has held, where the kernel's limit does not cover all of it.
#[cfg(target_os = "macos")]
fn resident() -> u64 {
    use nix::sys::resource::{UsageWho, getrusage};
    getrusage(UsageWho::RUSAGE_SELF)
        .ok()
        .and_then(|usage| u64::try_from(usage.max_rss()).ok())
        .unwrap_or(0)
}

#[cfg(not(target_os = "macos"))]
fn resident() -> u64 {
    0
}

/// Bytes `child` has asked for, in memory or in the page file; `None` when the system does not
/// say.
#[cfg(windows)]
pub(super) fn committed(child: &std::process::Child) -> Option<u64> {
    use std::os::windows::io::AsRawHandle as _;
    win32job::utils::get_process_memory_info(child.as_raw_handle() as isize)
        .ok()
        .map(|used| used.private_usage as u64)
}
