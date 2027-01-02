//! Kill a process's whole tree without `unsafe` or `libc`.
//!
//! `std` and `portable-pty` can only signal one pid (portable-pty sends
//! SIGHUP), and `pkill -s` is not portable: BSD/macOS `pkill` has no session
//! option. Instead a `ps` snapshot selects every process that descends from the
//! root, shares a process group with a member, or (Linux) shares its session,
//! and each of them gets `SIGKILL` from the system call. That also reaches orphans that were
//! re-parented to init and jobs that left the group (`set -m`). Windows has no
//! process groups: `taskkill /T` walks the tree instead.
//!
//! Callers must pass the pid of a root that is still *unreaped*: its pid cannot
//! be recycled until then, so the snapshot cannot match an unrelated process.

#[cfg(unix)]
use rustix::process::{Pid, Signal, kill_process, kill_process_group};
#[cfg(unix)]
use std::collections::HashSet;
use std::process::Stdio;
#[cfg(any(windows, test))]
use std::process::{Command, ExitStatus};

#[cfg(unix)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Proc {
    pid: i32,
    ppid: i32,
    pgid: i32,
    /// Session id; only reported (and trusted) on Linux.
    sid: Option<i32>,
}

/// Parse `ps -o pid=,ppid=,pgid=[,sid=]` rows; malformed rows are skipped.
#[cfg(unix)]
fn parse_ps(output: &str) -> Vec<Proc> {
    output
        .lines()
        .filter_map(|line| {
            let mut fields = line
                .split_whitespace()
                .map(|field| field.parse::<i32>().ok());
            Some(Proc {
                pid: fields.next()??,
                ppid: fields.next()??,
                pgid: fields.next()??,
                sid: fields.next().flatten(),
            })
        })
        .collect()
}

#[cfg(unix)]
fn snapshot() -> Option<Vec<Proc>> {
    let columns = if cfg!(target_os = "linux") {
        "pid=,ppid=,pgid=,sid="
    } else {
        "pid=,ppid=,pgid="
    };
    let output = crate::proc::login_env::system_command("ps")
        .args(["-A", "-o", columns])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| parse_ps(&String::from_utf8_lossy(&output.stdout)))
}

/// Pids belonging to `shell`'s tree, sorted. `own` (this process) and
/// `own_group` are never selected, nor are pids 0 and 1.
#[cfg(unix)]
fn members(procs: &[Proc], shell: i32, own: i32, own_group: Option<i32>) -> Vec<i32> {
    let mut pids: HashSet<i32> = HashSet::new();
    let mut groups: HashSet<i32> = HashSet::from([shell]);
    loop {
        let before = (pids.len(), groups.len());
        for proc in procs {
            let ours = proc.pid == shell
                || pids.contains(&proc.ppid)
                || groups.contains(&proc.pgid)
                || proc.sid == Some(shell);
            if ours && proc.pid > 1 && proc.pid != own && Some(proc.pgid) != own_group {
                pids.insert(proc.pid);
                if proc.pgid > 1 {
                    groups.insert(proc.pgid);
                }
            }
        }
        if (pids.len(), groups.len()) == before {
            break;
        }
    }
    let mut pids: Vec<i32> = pids.into_iter().collect();
    pids.sort_unstable();
    pids
}

#[cfg(any(windows, test))]
fn quiet(command: &mut Command) -> std::io::Result<ExitStatus> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
}

/// How long the shell of a macOS sandbox may take to end what is left of its command.
#[cfg(target_os = "macos")]
const SWEEP_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// When `root` is the shell around a macOS sandbox, end its command and let the shell inside end
/// what left the command's tree: only from inside can it be told.
#[cfg(target_os = "macos")]
fn let_sandbox_sweep(root: i32) {
    if !sweepers().contains(&root) {
        return;
    }
    let own = i32::try_from(std::process::id()).unwrap_or(0);
    let started = std::time::Instant::now();
    while started.elapsed() < SWEEP_WAIT {
        let spared = sweepers();
        // Ended, and waiting to be reaped.
        if !spared.contains(&root) {
            return;
        }
        let Some(procs) = snapshot() else {
            return;
        };
        let own_group = procs.iter().find(|p| p.pid == own).map(|p| p.pgid);
        let mut victims = members(&procs, root, own, own_group);
        victims.retain(|pid| !spared.contains(pid));
        sigkill(&victims);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// The running shells that end what a confined command leaves.
#[cfg(target_os = "macos")]
fn sweepers() -> HashSet<i32> {
    let output = crate::proc::login_env::system_command("ps")
        .args(["-A", "-ww", "-o", "pid=,command="])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    let Ok(output) = output else {
        return HashSet::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.trim_start().split_once(' '))
        .filter(|(_, command)| crate::sandbox::inside::sweeps(command))
        .filter_map(|(pid, _)| pid.parse().ok())
        .collect()
}

/// Send `signal` to `target`: a pid, or a negative process group id. The system call itself, so
/// no program is started; it finds no one once the process or group is gone.
#[cfg(unix)]
fn send(target: i32, signal: Signal) {
    let Some(pid) = target
        .checked_abs()
        .filter(|id| *id > 1)
        .and_then(Pid::from_raw)
    else {
        return;
    };
    let _ = if target < 0 {
        kill_process_group(pid, signal)
    } else {
        kill_process(pid, signal)
    };
}

/// `SIGKILL` the processes (group ids are negative).
#[cfg(unix)]
fn sigkill(targets: &[i32]) {
    for target in targets {
        send(*target, Signal::KILL);
    }
}

/// The process groups, other than its own, that the tree of the unreaped process `root_pid`
/// holds: what a signal to its group does not reach.
#[cfg(unix)]
pub(super) fn other_groups(root_pid: u32) -> Vec<u32> {
    let Some(root) = i32::try_from(root_pid).ok().filter(|&pid| pid > 1) else {
        return Vec::new();
    };
    let Some(procs) = snapshot() else {
        return Vec::new();
    };
    let own = i32::try_from(std::process::id()).unwrap_or(0);
    let own_group = procs.iter().find(|p| p.pid == own).map(|p| p.pgid);
    let tree = members(&procs, root, own, own_group);
    let groups: std::collections::BTreeSet<u32> = procs
        .iter()
        .filter(|proc| proc.pgid > 1 && proc.pgid != root && tree.contains(&proc.pid))
        .filter_map(|proc| u32::try_from(proc.pgid).ok())
        .collect();
    groups.into_iter().collect()
}

/// `SIGKILL` whole process groups; ids 0 and 1 (and `-1` = everything) are refused.
#[cfg(unix)]
pub fn kill_groups(pgids: &[i32]) {
    let targets: Vec<i32> = pgids
        .iter()
        .filter(|&&pgid| pgid > 1)
        .map(|pgid| -pgid)
        .collect();
    sigkill(&targets);
}

/// `SIGTERM` a whole process group, so that it can end by itself; ids 0 and 1 are refused.
#[cfg(unix)]
pub(super) fn terminate_group(pgid: i32) {
    if pgid > 1 {
        send(-pgid, Signal::TERM);
    }
}

/// Kill the tree of the unreaped process `root_pid` (`foreground` is a process group to take
/// down too when `ps` is unavailable, e.g. a pty's foreground group).
#[cfg(unix)]
pub fn kill_process_tree(root_pid: u32, foreground: Option<i32>) {
    let Some(shell) = i32::try_from(root_pid).ok().filter(|&pid| pid > 1) else {
        return;
    };
    let own = i32::try_from(std::process::id()).unwrap_or(0);
    #[cfg(target_os = "macos")]
    let_sandbox_sweep(shell);
    // Two passes: a child forked while the first snapshot was being acted on
    // is caught by the second. The killed root lingers as a zombie until reaped.
    for pass in 0..2 {
        let Some(procs) = snapshot() else {
            kill_groups(&[shell, foreground.unwrap_or(0)]);
            return;
        };
        let own_group = procs.iter().find(|p| p.pid == own).map(|p| p.pgid);
        let mut victims = members(&procs, shell, own, own_group);
        if pass > 0 {
            victims.retain(|&pid| pid != shell);
        }
        if victims.is_empty() {
            return;
        }
        sigkill(&victims);
    }
}

/// Kill the tree of the unreaped process `root_pid` with `taskkill /T /F`.
#[cfg(windows)]
pub fn kill_process_tree(root_pid: u32, _foreground: Option<i32>) {
    if root_pid == 0 {
        return;
    }
    let _ = quiet(crate::proc::login_env::system_command("taskkill").args([
        "/PID",
        &root_pid.to_string(),
        "/T",
        "/F",
    ]));
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;

    /// Whether `pid` names a live process (`kill -0`; zombies count as alive).
    fn is_pid_alive(pid: u32) -> bool {
        if pid == 0 || i32::try_from(pid).is_err() {
            return false;
        }
        quiet(crate::proc::command("kill").args(["-0", &pid.to_string()]))
            .is_ok_and(|status| status.success())
    }
    use std::time::{Duration, Instant};

    fn proc(pid: i32, ppid: i32, pgid: i32) -> Proc {
        Proc {
            pid,
            ppid,
            pgid,
            sid: None,
        }
    }

    #[test]
    fn parse_ps_reads_three_or_four_columns_and_skips_junk() {
        let parsed = parse_ps("    1     0     1\n  136 49466 49466\nPID PPID PGID\n\n 7 6\n");
        assert_eq!(parsed, vec![proc(1, 0, 1), proc(136, 49466, 49466)]);
        let linux = parse_ps(" 10 1 10 10\n 11 10 11 10\n");
        assert_eq!(linux[1].sid, Some(10));
        assert_eq!(
            linux[0],
            Proc {
                pid: 10,
                ppid: 1,
                pgid: 10,
                sid: Some(10)
            }
        );
    }

    #[test]
    fn members_follow_the_tree_process_groups_and_sessions() {
        let procs = [
            proc(1, 0, 1),
            proc(50, 1, 50),     // Lumen itself
            proc(100, 50, 100),  // the shell
            proc(101, 100, 100), // foreground child
            proc(102, 100, 102), // job-control background job
            proc(103, 102, 102), // its child
            proc(104, 1, 100),   // double-forked orphan left in the shell's group
            proc(105, 1, 102),   // orphan in the job's group
            proc(200, 1, 200),   // unrelated
            proc(201, 200, 200),
            Proc {
                pid: 300,
                ppid: 1,
                pgid: 300,
                sid: Some(100),
            }, // Linux session member
        ];
        assert_eq!(
            members(&procs, 100, 50, Some(50)),
            vec![100, 101, 102, 103, 104, 105, 300]
        );
    }

    #[test]
    fn members_never_select_pid_zero_one_this_process_or_its_group() {
        // A (corrupt) shell id of 1 or a member sharing Lumen's group must not
        // drag init or Lumen into the victim list.
        let procs = [
            proc(1, 0, 1),
            proc(50, 1, 50),
            proc(51, 50, 50),
            proc(100, 50, 100),
            proc(101, 100, 50),
        ];
        assert_eq!(members(&procs, 100, 50, Some(50)), vec![100]);
        assert!(
            members(&procs, 1, 50, Some(50))
                .iter()
                .all(|&pid| pid > 1 && pid != 50)
        );
    }

    #[test]
    fn kill_groups_refuses_reserved_ids_and_kills_a_real_group() {
        let mut command = crate::proc::command("sleep");
        command.arg("997");
        let Ok(mut child) = crate::proc::spawn_group(&mut command) else {
            return;
        };
        let pid = child.id();
        // `-1` would address every process: all of these must be refused.
        kill_groups(&[-1, 0, 1]);
        assert!(is_pid_alive(pid));
        kill_groups(&[i32::try_from(pid).unwrap_or(0)]);
        let status = child.wait();
        assert!(
            status.is_ok_and(|status| !status.success()),
            "group member must die"
        );
    }

    /// Run `script` in its own process group and wait until `min` processes
    /// belong to its tree; returns the shell and those pids.
    fn spawn_tree(script: &str, min: usize) -> Option<(std::process::Child, Vec<i32>)> {
        let mut command = crate::proc::command("/bin/sh");
        command.args(["-c", script]);
        let shell = crate::proc::spawn_group(&mut command).ok()?;
        let shell_pid = i32::try_from(shell.id()).ok()?;
        let own = i32::try_from(std::process::id()).ok()?;
        let deadline = Instant::now() + Duration::from_secs(60);
        while Instant::now() < deadline {
            let tree = snapshot()
                .map(|procs| members(&procs, shell_pid, own, None))
                .unwrap_or_default();
            if tree.len() >= min {
                return Some((shell, tree));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }

    fn assert_tree_dies(script: &str, min: usize) {
        let Some((mut shell, tree)) = spawn_tree(script, min) else {
            panic!("process tree did not start: {script}");
        };
        let shell_pid = shell.id();
        kill_process_tree(shell_pid, None);
        let _ = shell.wait();
        let deadline = Instant::now() + Duration::from_secs(60);
        while tree.iter().any(|&pid| is_pid_alive(pid as u32)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        for pid in tree {
            assert!(
                !is_pid_alive(pid as u32),
                "process {pid} survived kill_process_tree ({script})"
            );
        }
    }

    #[test]
    fn kill_process_tree_kills_job_control_jobs_which_sighup_cannot_reach() {
        // `set -m` puts the job in its own process group: a descendant, but
        // neither in the shell's group nor reached by a SIGHUP to the shell.
        assert_tree_dies("set -m; sleep 991 & sleep 993", 3);
    }

    #[test]
    fn kill_process_tree_kills_double_forked_orphans_in_the_shell_group() {
        // `(sleep &)` reparents the sleeper to init; it keeps the shell's group.
        assert_tree_dies("sleep 991 & (sleep 992 &); sleep 993", 4);
    }
}
