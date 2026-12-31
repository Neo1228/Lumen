//! Telling a process this user's earlier run started from another one that got its number, so
//! that leftovers can be ended and nothing else.
//!
//! On Unix a command leads a process group, named by the group id and the leader's start time.
//! Windows needs no such record: a command runs in a job that ends with the process that made it.

use std::process::Child;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// How long ended processes may take to leave after `SIGTERM`, before `SIGKILL`.
pub const TERM_GRACE: Duration = Duration::from_secs(5);
/// How long killed processes may take to leave.
#[cfg(unix)]
const KILL_WAIT: Duration = Duration::from_secs(5);

/// When this process has to be done, once it is quitting.
static LEAVE_BY: Mutex<Option<Instant>> = Mutex::new(None);

/// This process is quitting and has to be done by `by`: from then on nothing waits for a child
/// to leave by itself. `None` takes it back.
pub fn leave_by(by: Option<Instant>) {
    *LEAVE_BY.lock().unwrap_or_else(PoisonError::into_inner) = by;
}

/// Whether the time [`leave_by`] set has passed: a cancelled child is killed at once.
#[must_use]
pub fn out_of_time() -> bool {
    LEAVE_BY
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some_and(|by| Instant::now() >= by)
}

/// When a group's leader started, in the form this system can compare exactly.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ProcessStart {
    /// Linux: the boot and the clock ticks from it. Wall-clock time moves when the clock is set.
    Boot { boot: String, ticks: u64 },
    /// Elsewhere: seconds since the Unix epoch, as the system recorded them at the start.
    Epoch(u64),
}

/// When a child this process started itself began: what proves later that a process with its
/// number still is that child, without a process to ask at every start.
#[cfg(unix)]
#[derive(Clone, Debug)]
pub(super) struct Began {
    /// As the system tells it exactly, where reading it costs nothing (Linux).
    exact: Option<ProcessStart>,
    /// The clock before and after the start, in seconds since the epoch.
    between: (u64, u64),
}

/// When the child `pid` began, for the caller that read the clock (`asked`) just before it
/// started it. Call it right after the start.
#[cfg(unix)]
pub(super) fn began(pid: u32, asked: std::time::SystemTime) -> Option<Began> {
    let secs = |at: std::time::SystemTime| {
        let since = at.duration_since(std::time::UNIX_EPOCH).ok()?;
        Some(since.as_secs())
    };
    Some(Began {
        exact: cfg!(target_os = "linux")
            .then(|| process_start(pid))
            .flatten(),
        between: (secs(asked)?, secs(std::time::SystemTime::now())?),
    })
}

/// Whether the process `pid` is there and is the child that `began` then. A number without a
/// process proves nothing, and neither does one whose process started at another time: it may
/// be anybody's by now.
#[cfg(unix)]
pub(super) fn is_still(pid: u32, began: &Began) -> bool {
    let Some(found) = process_start(pid) else {
        return false;
    };
    match (&began.exact, &found) {
        (Some(recorded), _) => same_start(recorded, &found) == Some(true),
        (None, ProcessStart::Epoch(at)) => {
            let (from, to) = began.between;
            from.saturating_sub(2) <= *at && *at <= to.saturating_add(2)
        }
        (None, ProcessStart::Boot { .. }) => false,
    }
}

/// Kill at once the tree of every child of `started` that [`is_still`] itself, with what it
/// started in other groups. Nothing is waited for, and a number that proves nothing gets no
/// signal: not a group whose leader is gone either, though members of it may be left.
#[cfg(unix)]
pub(super) fn kill_proved(started: &[(u32, Began)]) {
    let own = own_group();
    for (pid, began) in started {
        if own != Some(*pid) && is_still(*pid, began) {
            crate::proc::kill_process_tree(*pid, None);
        }
    }
}

/// The process id of a child for as long as it is not reaped, shared with whoever has to kill
/// it when the thread that waits for it is late. A reaped child's number may be another
/// process's by now; an unreaped one's cannot.
#[derive(Clone, Debug, Default)]
pub struct Unreaped(std::sync::Arc<Mutex<Option<u32>>>);

impl Unreaped {
    #[must_use]
    pub fn of(child: &Child) -> Self {
        Self(std::sync::Arc::new(Mutex::new(Some(child.id()))))
    }

    fn held(&self) -> std::sync::MutexGuard<'_, Option<u32>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `child.try_wait()`. The thread that owns the child looks at it only through this and
    /// [`Unreaped::running`], so that the number is given up in the moment the child is reaped.
    ///
    /// # Errors
    /// As `try_wait`. The number counts as given up then.
    pub fn try_wait(&self, child: &mut Child) -> std::io::Result<Option<std::process::ExitStatus>> {
        let mut held = self.held();
        let waited = child.try_wait();
        if !matches!(waited, Ok(None)) {
            *held = None;
        }
        waited
    }

    /// Whether the child still runs.
    pub fn running(&self, child: &mut Child) -> bool {
        matches!(self.try_wait(child), Ok(None))
    }

    /// Give the number up before a wait that blocks: nobody else signals it from here on.
    pub fn release(&self) {
        *self.held() = None;
    }

    /// Kill the child's tree if the child is not reaped yet; whether it was not. Its owner
    /// cannot reap it meanwhile.
    #[must_use]
    pub fn kill_tree(&self) -> bool {
        let held = self.held();
        let Some(pid) = *held else {
            return false;
        };
        crate::proc::kill_process_tree(pid, None);
        true
    }
}

/// A process group by its id and its leader's start.
#[cfg(unix)]
type Group = (u32, Option<ProcessStart>);

/// How often the tree of a child that was asked to leave is looked at again.
#[cfg(unix)]
const STRAY_LOOK: Duration = Duration::from_millis(100);

/// What is left of a process group recorded earlier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupState {
    /// Nothing of it runs: the group is empty, or its number now belongs to another process.
    Gone,
    /// Processes of it still run.
    Running,
    /// A group with its number runs, but it cannot be told whose it is. It is left alone.
    Unknown,
}

/// A name for this computer that stays the same across restarts, to tell a process record of
/// another computer sharing the folder. Empty when the system offers none.
#[must_use]
pub fn machine_id() -> &'static str {
    static ID: LazyLock<String> = LazyLock::new(read_machine_id);
    &ID
}

#[cfg(target_os = "linux")]
fn read_machine_id() -> String {
    ["/etc/machine-id", "/proc/sys/kernel/hostname"]
        .iter()
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .map(|text| text.trim().to_owned())
        .find(|text| !text.is_empty())
        .unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn read_machine_id() -> String {
    output(
        crate::proc::login_env::system_command("/usr/sbin/ioreg").args([
            "-rd1",
            "-c",
            "IOPlatformExpertDevice",
        ]),
    )
    .and_then(|text| {
        let line = text.lines().find(|line| line.contains("IOPlatformUUID"))?;
        line.split('"').nth(3).map(str::to_owned)
    })
    .unwrap_or_default()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn read_machine_id() -> String {
    crate::proc::login_env::var("COMPUTERNAME").unwrap_or_default()
}

#[cfg(unix)]
fn output(command: &mut std::process::Command) -> Option<String> {
    let out = command
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// When process `pid` started. `None` when it does not run or the system does not tell.
#[cfg(target_os = "linux")]
#[must_use]
pub fn process_start(pid: u32) -> Option<ProcessStart> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    Some(ProcessStart::Boot {
        boot: boot_id()?,
        ticks: stat_ticks(&stat)?,
    })
}

#[cfg(target_os = "linux")]
fn boot_id() -> Option<String> {
    let id = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    Some(id.trim().to_owned()).filter(|id| !id.is_empty())
}

/// The start time of a `/proc/<pid>/stat` line: its 22nd field. The second is the command in
/// parentheses, which may hold spaces and parentheses itself.
#[cfg(any(target_os = "linux", test))]
fn stat_ticks(stat: &str) -> Option<u64> {
    let rest = &stat[stat.rfind(')')? + 1..];
    rest.split_whitespace().nth(19)?.parse().ok()
}

/// When process `pid` started. `None` when it does not run or the system does not tell.
#[cfg(all(unix, not(target_os = "linux")))]
#[must_use]
pub fn process_start(pid: u32) -> Option<ProcessStart> {
    // A fixed locale and time zone: two processes of different settings must read the same time.
    let text = output(
        crate::proc::login_env::system_command("ps")
            .args(["-o", "lstart=", "-p", &pid.to_string()])
            .env("LC_ALL", "C")
            .env("TZ", "UTC0"),
    )?;
    parse_lstart(&text).map(ProcessStart::Epoch)
}

/// Windows contains what it starts in a job, so no start time is recorded there.
#[cfg(not(unix))]
#[must_use]
pub fn process_start(_pid: u32) -> Option<ProcessStart> {
    None
}

/// `Wed Dec 30 10:55:00 2026` in UTC.
#[cfg(any(all(unix, not(target_os = "linux")), test))]
fn parse_lstart(text: &str) -> Option<u64> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut fields = text.split_whitespace().skip(1);
    let name = fields.next()?;
    let month = MONTHS.iter().position(|month| *month == name)? + 1;
    let day: u32 = fields.next()?.parse().ok()?;
    let time = fields.next()?;
    let year: u32 = fields.next()?.parse().ok()?;
    let iso = format!("{year:04}-{month:02}-{day:02}T{time}Z");
    u64::try_from(crate::civil::parse_iso8601(&iso)?).ok()
}

/// The ids of every process group with a process in it: a cheap first look before asking about
/// recorded groups one by one. `None` when the system does not tell.
#[cfg(unix)]
#[must_use]
pub fn live_groups() -> Option<std::collections::HashSet<u32>> {
    let table =
        output(crate::proc::login_env::system_command("ps").args(["-A", "-o", "pgid=,stat="]))?;
    Some(
        table
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                let group = fields.next()?.parse().ok()?;
                (!fields.next()?.starts_with('Z')).then_some(group)
            })
            .collect(),
    )
}

/// Nothing outlives the job it ran in.
#[cfg(not(unix))]
#[must_use]
pub fn live_groups() -> Option<std::collections::HashSet<u32>> {
    Some(std::collections::HashSet::new())
}

/// The pid of `pid`, of every process it descends from, and of its process group: what a
/// command can be told by when the key it was handed is gone. Where the system does not tell,
/// only `pid` itself.
#[must_use]
pub fn ancestry(pid: u32) -> Vec<u32> {
    #[cfg(unix)]
    {
        with_ancestors(pid)
    }
    #[cfg(not(unix))]
    {
        vec![pid]
    }
}

#[cfg(unix)]
fn with_ancestors(pid: u32) -> Vec<u32> {
    let mut found = vec![pid];
    if let Some(table) =
        output(crate::proc::login_env::system_command("ps").args(["-A", "-o", "pid=,ppid=,pgid="]))
    {
        let rows: std::collections::HashMap<u32, (u32, u32)> = table
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace().map(str::parse::<u32>);
                Some((
                    fields.next()?.ok()?,
                    (fields.next()?.ok()?, fields.next()?.ok()?),
                ))
            })
            .collect();
        let mut at = pid;
        while let Some(&(parent, _)) = rows.get(&at) {
            if parent <= 1 || found.contains(&parent) {
                break;
            }
            found.push(parent);
            at = parent;
        }
        // Last: the group's leader is often an ancestor too and must not end the walk.
        if let Some(&(_, group)) = rows.get(&pid)
            && group > 1
            && !found.contains(&group)
        {
            found.push(group);
        }
    }
    found
}

/// Whether two readings are of one start. `None` when their forms cannot be compared.
#[cfg(any(unix, test))]
fn same_start(recorded: &ProcessStart, found: &ProcessStart) -> Option<bool> {
    match (recorded, found) {
        (
            ProcessStart::Boot { boot, ticks },
            ProcessStart::Boot {
                boot: now,
                ticks: found,
            },
        ) => Some(boot == now && ticks == found),
        (ProcessStart::Epoch(recorded), ProcessStart::Epoch(found)) => {
            Some(recorded.abs_diff(*found) <= 2)
        }
        _ => None,
    }
}

/// Whether the group was recorded in an earlier boot, which nothing survives.
#[cfg(unix)]
fn from_another_boot(recorded: Option<&ProcessStart>) -> bool {
    #[cfg(target_os = "linux")]
    if let Some(ProcessStart::Boot { boot, .. }) = recorded {
        return boot_id().is_some_and(|now| now != *boot);
    }
    let _ = recorded;
    false
}

/// Whether the group `pgid`, whose leader started at `leader_start`, still runs. A leader with
/// another start time is not the recorded one; members whose leader has ended are.
#[cfg(unix)]
#[must_use]
pub fn group_state(pgid: u32, leader_start: Option<&ProcessStart>) -> GroupState {
    if from_another_boot(leader_start) {
        return GroupState::Gone;
    }
    let Some(table) =
        output(crate::proc::login_env::system_command("ps").args(["-A", "-o", "pid=,pgid=,stat="]))
    else {
        return GroupState::Unknown;
    };
    let (mut members, mut leader) = (false, false);
    for line in table.lines() {
        let mut fields = line.split_whitespace();
        let (Some(pid), Some(group), Some(stat)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let (Ok(pid), Ok(group)) = (pid.parse::<u32>(), group.parse::<u32>()) else {
            continue;
        };
        leader |= pid == pgid;
        members |= group == pgid && !stat.starts_with('Z');
    }
    if !members {
        return GroupState::Gone;
    }
    if !leader {
        return GroupState::Running;
    }
    let found = process_start(pgid);
    match leader_start
        .zip(found.as_ref())
        .and_then(|(recorded, found)| same_start(recorded, found))
    {
        Some(true) => GroupState::Running,
        Some(false) => GroupState::Gone,
        None => GroupState::Unknown,
    }
}

/// Nothing outlives the job it ran in.
#[cfg(not(unix))]
#[must_use]
pub fn group_state(_pgid: u32, _leader_start: Option<&ProcessStart>) -> GroupState {
    GroupState::Gone
}

/// Whether the group has a process that runs, whoever it belongs to.
#[cfg(unix)]
fn has_members(pgid: u32) -> bool {
    live_groups().is_none_or(|groups| groups.contains(&pgid))
}

/// End the recorded group: `SIGTERM`, then after `grace` `SIGKILL` to the tree, and wait for it
/// to be empty. This process's own group is never ended, and neither is one that cannot be told
/// apart.
#[must_use]
pub fn end_group(pgid: u32, leader_start: Option<&ProcessStart>, grace: Duration) -> GroupState {
    // There are no groups to signal: a job already ends with its owner.
    #[cfg(not(unix))]
    let _ = grace;
    let state = group_state(pgid, leader_start);
    if state != GroupState::Running || own_group() == Some(pgid) {
        return state;
    }
    #[cfg(unix)]
    if let Ok(group) = i32::try_from(pgid) {
        crate::proc::tree::terminate_group(group);
        let deadline = Instant::now() + grace;
        while Instant::now() < deadline && has_members(pgid) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let deadline = Instant::now() + KILL_WAIT;
        while group_state(pgid, leader_start) == GroupState::Running {
            // Also what left the group but descends from the leader, while there is one.
            crate::proc::kill_process_tree(pgid, None);
            crate::proc::kill_groups(&[group]);
            if Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    group_state(pgid, leader_start)
}

/// Ask the group of a child that is not reaped, so that the number is its own, to leave, and
/// wait for it up to `grace`. Whether it is empty; the caller kills what stays.
#[must_use]
pub fn ask_unreaped_group(pgid: u32, grace: Duration) -> bool {
    #[cfg(unix)]
    if let Ok(group) = i32::try_from(pgid)
        && own_group() != Some(pgid)
    {
        crate::proc::tree::terminate_group(group);
        return wait_until(Instant::now() + grace, || !has_members(pgid));
    }
    #[cfg(not(unix))]
    let _ = (pgid, grace);
    false
}

/// Add to `strays` the other groups in the tree of the unreaped process `root_pid`. Look
/// while it lives: once it is gone, nothing tells they were its own.
#[cfg(unix)]
fn look_for_strays(strays: &mut Vec<Group>, root_pid: u32) {
    for group in crate::proc::tree::other_groups(root_pid) {
        if !strays.iter().any(|(known, _)| *known == group) {
            strays.push((group, process_start(group)));
        }
    }
}

/// End a running child and what it started, the same way: `SIGTERM` to its group first, so that
/// it can end its own command trees, then after `grace` the `SIGKILL` of [`crate::proc::kill_tree`].
/// What it started in other process groups and did not end itself gets the rest of `grace`.
pub fn end_child(child: &mut Child, grace: Duration) {
    end_child_asking(child, grace, &mut |child| {
        matches!(child.try_wait(), Ok(None))
    });
}

/// [`end_child`] for a child that somebody else may have to kill while it is not reaped:
/// `running` is the one way this looks at it (see [`Unreaped::running`]).
pub fn end_child_asking(
    child: &mut Child,
    grace: Duration,
    running: &mut dyn FnMut(&mut Child) -> bool,
) {
    #[cfg(unix)]
    let deadline = Instant::now() + grace;
    #[cfg(unix)]
    let mut strays = Vec::new();
    #[cfg(unix)]
    if let Ok(group) = i32::try_from(child.id())
        && running(child)
    {
        look_for_strays(&mut strays, child.id());
        crate::proc::tree::terminate_group(group);
        let mut looked = Instant::now();
        let gone = wait_until(deadline, || {
            if !running(child) {
                return !has_members(child.id());
            }
            // What it starts in a group of its own while it leaves, a tool to clean up with,
            // is its own too. What it starts between the last look and its end is missed.
            if looked.elapsed() >= STRAY_LOOK {
                look_for_strays(&mut strays, child.id());
                looked = Instant::now();
            }
            false
        });
        // The number of a group that is gone may be another's by now.
        if gone {
            end_strays(&strays, deadline);
            return;
        }
    }
    #[cfg(not(unix))]
    let _ = grace;
    let still_runs = running(child);
    if still_runs {
        // Its number is its own: take the whole tree.
        crate::proc::kill_process_tree(child.id(), None);
    }
    // Reaped: only members left in its group can remain.
    #[cfg(unix)]
    if !still_runs {
        crate::proc::kill_groups(&[i32::try_from(child.id()).unwrap_or(0)]);
    }
    let _ = child.kill();
    #[cfg(unix)]
    end_strays(&strays, deadline);
}

/// Look every 20 ms whether it is `done`, until `deadline` or this process is out of time.
/// Whether it was.
#[cfg(unix)]
fn wait_until(deadline: Instant, mut done: impl FnMut() -> bool) -> bool {
    loop {
        if done() {
            return true;
        }
        if Instant::now() >= deadline || out_of_time() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Ask the groups that are left to leave, all at once, and kill what stays past `deadline`,
/// their one deadline. Only a group whose leader still is the one seen when it was looked up.
/// Nothing is waited for after the kill: a group that hangs in the system holds nobody up.
#[cfg(unix)]
fn end_strays(strays: &[Group], deadline: Instant) {
    let left = || {
        strays
            .iter()
            .filter(|(group, _)| has_members(*group))
            .filter(|(group, start)| group_state(*group, start.as_ref()) == GroupState::Running)
    };
    for group in left().filter_map(|(group, _)| i32::try_from(*group).ok()) {
        crate::proc::tree::terminate_group(group);
    }
    wait_until(deadline, || left().next().is_none());
    let own = own_group();
    for (group, _) in left().filter(|(group, _)| own != Some(*group)) {
        // Also what left the group but descends from the leader, while there is one.
        crate::proc::kill_process_tree(*group, None);
        crate::proc::kill_groups(&[i32::try_from(*group).unwrap_or(0)]);
    }
}

#[cfg(unix)]
fn own_group() -> Option<u32> {
    output(crate::proc::login_env::system_command("ps").args([
        "-o",
        "pgid=",
        "-p",
        &std::process::id().to_string(),
    ]))?
    .trim()
    .parse()
    .ok()
}

#[cfg(not(unix))]
fn own_group() -> Option<u32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn ancestry_goes_past_the_leader_of_the_process_group() {
        // A shell that leads its group with a child in it, as every tool command runs.
        let mut command = crate::proc::command("/bin/sh");
        command
            .args(["-c", "sleep 600 & echo $!; wait"])
            .stdout(std::process::Stdio::piped());
        let Ok(mut child) = crate::proc::spawn_group(&mut command) else {
            panic!("spawn");
        };
        let mut line = String::new();
        if let Some(out) = child.stdout.take() {
            let _ = std::io::BufRead::read_line(&mut std::io::BufReader::new(out), &mut line);
        }
        let inner: u32 = line.trim().parse().unwrap_or(0);
        let found = ancestry(inner);
        crate::proc::kill_process_tree(child.id(), None);
        let _ = child.wait();
        assert_eq!(found[..2], [inner, child.id()], "{found:?}");
        assert!(found.contains(&std::process::id()), "{found:?}");
    }

    #[test]
    fn a_start_time_reads_as_seconds_since_the_epoch() {
        assert_eq!(
            parse_lstart("Thu Jan  1 00:01:40 1970\n"),
            Some(100),
            "one digit days are padded with a space"
        );
        assert_eq!(parse_lstart("gibberish"), None);
    }

    #[test]
    fn a_linux_start_is_the_boot_and_its_ticks_compared_exactly() {
        let line = format!("7 (a) b)) S {} 4242 0", vec!["0"; 18].join(" "));
        assert_eq!(stat_ticks(&line), Some(4242));
        let at = |boot: &str, ticks| ProcessStart::Boot {
            boot: boot.to_owned(),
            ticks,
        };
        assert_eq!(same_start(&at("x", 5), &at("x", 5)), Some(true));
        assert_eq!(same_start(&at("x", 5), &at("x", 6)), Some(false));
        assert_eq!(same_start(&at("x", 5), &at("y", 5)), Some(false));
        assert_eq!(same_start(&at("x", 5), &ProcessStart::Epoch(5)), None);
        for start in [at("x", 5), ProcessStart::Epoch(9)] {
            let text = serde_json::to_string(&start).unwrap_or_default();
            assert_eq!(
                serde_json::from_str::<ProcessStart>(&text).ok(),
                Some(start)
            );
        }
    }

    #[cfg(unix)]
    fn group(script: &str) -> Child {
        let mut command = crate::proc::command("/bin/sh");
        command.args(["-c", script]);
        match crate::proc::spawn_group(&mut command) {
            Ok(child) => child,
            Err(err) => panic!("spawn: {err}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn only_the_recorded_group_is_ended() {
        let mut child = group("sleep 600 & sleep 600");
        let pgid = child.id();
        let started = process_start(pgid);
        assert!(started.is_some(), "the system tells when it started");
        let started = started.as_ref();
        #[cfg(not(target_os = "linux"))]
        let other = ProcessStart::Epoch(1);
        #[cfg(target_os = "linux")]
        let other = ProcessStart::Boot {
            boot: "an earlier boot".to_owned(),
            ticks: 1,
        };
        assert_eq!(end_group(pgid, Some(&other), TERM_GRACE), GroupState::Gone);
        assert_eq!(group_state(pgid, started), GroupState::Running);
        assert_eq!(end_group(pgid, None, TERM_GRACE), GroupState::Unknown);
        // The leader ends; what it started is still its group.
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(group_state(pgid, started), GroupState::Running);
        assert_eq!(end_group(pgid, started, TERM_GRACE), GroupState::Gone);
        assert!(!machine_id().is_empty());
    }

    #[cfg(unix)]
    fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_term_lets_the_leader_end_what_it_started_in_another_group() {
        let dir = crate::testutil::TestDir::with_prefix("lumen-term", "tree");
        let file = dir.join("other");
        // `set -m` puts the job in a group of its own, out of reach of the leader's group.
        let script = format!(
            "set -m; sleep 600 & other=$!; set +m; trap 'kill -KILL $other; exit 0' TERM; \
             echo $other > '{}'; while :; do sleep 0.05; done",
            file.display()
        );
        let mut child = group(&script);
        let read = || {
            std::fs::read_to_string(&file)
                .ok()
                .and_then(|text| text.trim().parse::<u32>().ok())
        };
        wait_for("the job", || read().is_some());
        let other = read().unwrap_or_default();
        end_child(&mut child, TERM_GRACE);
        let status = child.wait().ok().and_then(|status| status.code());
        assert_eq!(status, Some(0), "the leader left by itself");
        wait_for("the other group", || !has_members(other));
    }

    #[cfg(unix)]
    #[test]
    fn what_the_leader_leaves_in_another_group_is_asked_before_it_is_killed() {
        let dir = crate::testutil::TestDir::with_prefix("lumen-term", "strays");
        let (polite, deaf, left) = (dir.join("polite"), dir.join("deaf"), dir.join("left"));
        // Each job says when its trap is set; the leader leaves without ending either.
        let script = format!(
            "set -m; (trap 'echo asked > \"{left}\"; exit 0' TERM; \
             sh -c 'echo $PPID' > '{polite}'; while :; do sleep 0.05; done) & \
             (trap '' TERM; sh -c 'echo $PPID' > '{deaf}'; while :; do sleep 0.05; done) & \
             set +m; trap 'exit 0' TERM; while :; do sleep 0.05; done",
            left = left.display(),
            polite = polite.display(),
            deaf = deaf.display(),
        );
        let mut child = group(&script);
        let read = |path: &std::path::Path| {
            std::fs::read_to_string(path)
                .ok()
                .and_then(|text| text.trim().parse::<u32>().ok())
        };
        wait_for("both jobs", || {
            read(&polite).is_some() && read(&deaf).is_some()
        });
        end_child(&mut child, Duration::from_secs(3));
        let _ = child.wait();
        assert!(left.exists(), "asked to leave first");
        for job in [polite, deaf] {
            let job = read(&job).unwrap_or_default();
            assert!(!has_members(job), "still runs: {job}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_group_started_while_the_leader_leaves_is_ended_too() {
        let dir = crate::testutil::TestDir::with_prefix("lumen-term", "late-stray");
        let (ready, late) = (dir.join("ready"), dir.join("late"));
        // Asked to leave, it starts a job in a group of its own and takes a second over
        // leaving: the job is not there when the request is sent.
        let script = format!(
            "trap 'set -m; sleep 600 & echo $! > \"{late}.new\"; set +m; \
             mv \"{late}.new\" \"{late}\"; sleep 1; exit 0' TERM; \
             : > '{ready}'; while :; do sleep 0.05; done",
            late = late.display(),
            ready = ready.display(),
        );
        let mut child = group(&script);
        wait_for("the trap", || ready.exists());
        end_child(&mut child, Duration::from_secs(20));
        let _ = child.wait();
        let job = std::fs::read_to_string(&late)
            .ok()
            .and_then(|text| text.trim().parse::<u32>().ok())
            .unwrap_or_default();
        assert!(job > 1, "the leader started its job");
        wait_for("the late group", || !has_members(job));
    }

    #[cfg(unix)]
    #[test]
    fn a_child_that_ignores_term_is_killed_once_this_process_is_out_of_time() {
        let dir = crate::testutil::TestDir::with_prefix("lumen-term", "out-of-time");
        let ready = dir.join("ready");
        let mut child = group(&format!(
            "trap '' TERM; : > '{}'; while :; do sleep 0.05; done",
            ready.display()
        ));
        wait_for("the trap", || ready.exists());
        // So long that only being out of time explains an early end.
        let grace = Duration::from_secs(30);
        let left = Duration::from_millis(300);
        let before = Instant::now();
        leave_by(Some(before + left));
        end_child(&mut child, grace);
        leave_by(None);
        let _ = child.wait();
        assert!(before.elapsed() >= left, "asked first");
        assert!(
            before.elapsed() < grace / 2,
            "it waited for the child to leave: {:?}",
            before.elapsed()
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_group_that_ignores_term_is_killed_after_the_grace() {
        let dir = crate::testutil::TestDir::with_prefix("lumen-term", "stubborn");
        let ready = dir.join("ready");
        let mut child = group(&format!(
            "trap '' TERM; : > '{}'; while :; do sleep 0.05; done",
            ready.display()
        ));
        wait_for("the trap", || ready.exists());
        let grace = Duration::from_millis(300);
        let before = Instant::now();
        let pgid = child.id();
        let started = process_start(pgid);
        let ending = std::thread::spawn(move || child.wait());
        assert_eq!(end_group(pgid, started.as_ref(), grace), GroupState::Gone);
        assert!(before.elapsed() >= grace, "killed only after the grace");
        assert!(ending.join().is_ok_and(|waited| waited.is_ok()));
    }
}
