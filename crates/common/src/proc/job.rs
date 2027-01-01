//! Keeping a command and everything it starts together on Windows, in a Job Object.
//!
//! This is process containment, not a sandbox: the processes end with the job, but they keep
//! the user's access to files and the network. Restricting that needs restricted tokens or an
//! AppContainer, for which there is no safe wrapper. Processes that another service starts on
//! request (WMI, Task Scheduler) are not in the job, nor is a child started in the instant
//! before the command was assigned to it.
//!
//! Unix needs none of this, so the module exists only on Windows: there a command leads a
//! process group that is killed when it ends.

use std::os::windows::io::AsRawHandle;
use std::process::Child;

/// Ends the processes it holds when dropped: its handle closes, and the job was told to kill
/// on close.
#[must_use = "dropping it ends the processes at once"]
pub struct Containment {
    _job: win32job::Job,
}

impl std::fmt::Debug for Containment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Containment").finish_non_exhaustive()
    }
}

/// Put `child` in a job of its own. `None` when the system refuses; the caller's tree kill
/// still applies then.
#[must_use]
pub fn contain(child: &Child) -> Option<Containment> {
    hold(child, &mut win32job::ExtendedLimitInfo::new())
}

/// [`contain`], with at most `memory` bytes in physical memory. The safe wrapper has no limit on
/// what a process commits beyond that; the caller watches it.
#[must_use]
pub fn contain_within(child: &Child, memory: u64) -> Option<Containment> {
    let mut limits = win32job::ExtendedLimitInfo::new();
    limits.limit_working_memory(1 << 20, usize::try_from(memory).ok()?);
    hold(child, &mut limits)
}

fn hold(child: &Child, limits: &mut win32job::ExtendedLimitInfo) -> Option<Containment> {
    limits.limit_kill_on_job_close();
    let job = win32job::Job::create_with_limit_info(limits).ok()?;
    job.assign_process(child.as_raw_handle() as isize).ok()?;
    Some(Containment { _job: job })
}

#[cfg(test)]
mod tests {
    use std::process::Stdio;

    use super::*;

    #[test]
    fn dropping_the_job_ends_what_the_command_left_running() {
        let dir = crate::testutil::TestDir::with_prefix("lumen-job", "left");
        let marker = dir.join("still-running");
        // The background `cmd` waits about two seconds and then writes the marker.
        let script = format!(
            "start /b cmd /c \"ping -n 3 127.0.0.1 >nul & echo x > \"{}\"\"",
            marker.display()
        );
        let mut command = crate::proc::script_command("-c", &script);
        command.stdout(Stdio::null()).stderr(Stdio::null());
        let mut child = command.spawn().expect("spawn");
        let job = contain(&child);
        assert!(job.is_some());
        child.wait().expect("wait");
        drop(job);
        let _ = crate::proc::command("ping")
            .args(["-n", "5", "127.0.0.1"])
            .stdout(Stdio::null())
            .status();
        assert!(!marker.exists(), "the background process outlived the job");
    }
}
