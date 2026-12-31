//! Ending what this process started when it quits on purpose: the runs it drives are marked,
//! what they have running is asked to leave, and killed once [`QUIT_GRACE`] is over.
//!
//! Every agent, reviewer, gate command and planner holds a `Ticket` from before its dispatch
//! is recorded until its result is applied, and so does the checkout of a worktree. A process
//! that is not listed here was started by someone else and is never touched. The thread that
//! waits for a process ends it; when that thread is late, the quit kills the process itself,
//! and only while it is not reaped or proved to be the one that was started, so no signal goes
//! to a number that may belong to another process.
//!
//! No step waits for another process: the mark takes no lock, and whoever waits for the store's
//! lock gives up once this process quits.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use lumen_common::proc::turn_env::TurnEnv;
use lumen_common::proc::{Unreaped, leave_by};

use crate::store::Store;

/// How long what is asked to leave has before it is killed. One bound for everything at once.
pub const QUIT_GRACE: Duration = Duration::from_secs(2);
/// The longest wait for a dispatch under way to record its process, then for killed processes,
/// and then for their reports.
const SETTLE: Duration = Duration::from_secs(1);
/// The longest [`Quit::wait`] waits, besides the time the system takes to kill.
pub const QUIT_LIMIT: Duration = QUIT_GRACE.saturating_add(SETTLE.saturating_mul(3));

/// How far one piece of work is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Its process is being started and recorded.
    Launching,
    /// A thread waits for its process.
    Waiting,
    /// Its process is gone; the result is not applied yet.
    Reporting,
}

#[derive(Default)]
struct Flags {
    /// Time to ask the process to leave.
    end: Arc<AtomicBool>,
    /// It was ended because this process quits: what it came to says nothing about the work.
    ended: AtomicBool,
}

struct Work {
    data_dir: PathBuf,
    phase: Phase,
    /// Whether the quit question counts it as an agent at work.
    counted: bool,
    /// The process for as long as it is not reaped. The thread that waits for it ends it; a
    /// quit that ran out of patience does it too.
    process: Option<Unreaped>,
    /// Of a provider agent, whose host may not come back from its turn.
    turn: Option<TurnEnv>,
    flags: Arc<Flags>,
}

#[derive(Default)]
struct Registry {
    next: u64,
    /// Data folders nothing starts for any more, with the time until which a write still waits
    /// for the lock of their store.
    closed: HashMap<PathBuf, Instant>,
    work: HashMap<u64, Work>,
    /// The runs this process has the driver lock of, with their data folder.
    driven: HashMap<u64, (PathBuf, String)>,
}

impl Registry {
    fn of<'a>(&'a self, data_dir: &'a Path) -> impl Iterator<Item = &'a Work> {
        self.work
            .values()
            .filter(move |work| work.data_dir == data_dir)
    }

    fn any_in(&self, data_dir: &Path, phases: &[Phase]) -> bool {
        self.of(data_dir).any(|work| phases.contains(&work.phase))
    }

    fn drives_any(&self, data_dir: &Path) -> bool {
        self.driven.values().any(|(dir, _)| dir == data_dir)
    }

    fn next_id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// Whether nothing starts for `data_dir` any more: a quit began for it, or a signal asked
    /// this process to end and the quit is about to begin.
    fn closed_for(&self, data_dir: &Path) -> bool {
        lumen_core::shutdown::requested() || self.closed.contains_key(data_dir)
    }

    /// What has not ended: the processes, and the turns of provider agents.
    fn unended(&self, data_dir: &Path) -> (Vec<Unreaped>, Vec<TurnEnv>) {
        let left = || {
            self.of(data_dir)
                .filter(|work| work.phase != Phase::Reporting)
        };
        (
            left().filter_map(|work| work.process.clone()).collect(),
            left().filter_map(|work| work.turn.clone()).collect(),
        )
    }
}

static REGISTRY: LazyLock<(Mutex<Registry>, Condvar)> = LazyLock::new(Default::default);

fn registry() -> MutexGuard<'static, Registry> {
    REGISTRY.0.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Wait up to `limit` while `busy`.
fn wait_while(limit: Duration, busy: impl Fn(&Registry) -> bool) {
    let deadline = Instant::now() + limit;
    let mut held = registry();
    while busy(&held) {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        held = REGISTRY
            .1
            .wait_timeout(held, left)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
}

/// The place of a run in the list of those this process drives, for as long as it does.
#[derive(Debug)]
pub(crate) struct Driven(u64);

pub(crate) fn drives(data_dir: &Path, run_id: &str) -> Driven {
    let mut held = registry();
    let id = held.next_id();
    let run = (data_dir.to_path_buf(), run_id.to_owned());
    held.driven.insert(id, run);
    Driven(id)
}

impl Drop for Driven {
    fn drop(&mut self) {
        registry().driven.remove(&self.0);
    }
}

/// The place of one piece of work in the list of what this process has running.
pub(crate) struct Ticket {
    id: u64,
    flags: Arc<Flags>,
}

/// List the work of an agent, a gate or a planner before it is recorded or started. `None`
/// once the process quits: nothing may start then.
pub(crate) fn enter(data_dir: &Path) -> Option<Ticket> {
    list(data_dir, true)
}

/// [`enter`] for work beside the agents, which a quit ends too and its question does not count.
pub(crate) fn enter_beside(data_dir: &Path) -> Option<Ticket> {
    list(data_dir, false)
}

fn list(data_dir: &Path, counted: bool) -> Option<Ticket> {
    let mut held = registry();
    if held.closed_for(data_dir) {
        return None;
    }
    let id = held.next_id();
    let flags = Arc::new(Flags::default());
    held.work.insert(
        id,
        Work {
            data_dir: data_dir.to_path_buf(),
            phase: Phase::Launching,
            counted,
            process: None,
            turn: None,
            flags: Arc::clone(&flags),
        },
    );
    Some(Ticket { id, flags })
}

/// Whether this process is quitting and starts nothing for `data_dir`. From then on a process
/// that ends without success says nothing about its work: whatever stops Lumen may have
/// stopped it too, before the quit came to ask it. A service manager signals every process of
/// a unit at once, and a console sends its Ctrl+C to all of them.
pub(crate) fn closed(data_dir: &Path) -> bool {
    registry().closed_for(data_dir)
}

/// Whether a write may go on waiting for the lock of the store in `data_dir`: not once a quit
/// has given the dispatches under way their time. Another process may hold the lock for long,
/// and nothing of a quit waits for that.
pub(crate) fn waits_for_lock(data_dir: &Path) -> bool {
    registry()
        .closed
        .get(data_dir)
        .is_none_or(|until| Instant::now() < *until)
}

impl Ticket {
    fn change(&self, change: impl FnOnce(&mut Work)) {
        if let Some(work) = registry().work.get_mut(&self.id) {
            change(work);
        }
        REGISTRY.1.notify_all();
    }

    /// The next process of the same work is about to be started, on the thread that waits.
    pub(crate) fn launching(&self) {
        self.change(|work| {
            work.phase = Phase::Launching;
            work.process = None;
        });
    }

    /// The process was started and is being recorded. `process` tells for how long its number
    /// is its own.
    pub(crate) fn spawned(&self, process: Unreaped) {
        self.change(|work| {
            if work.phase == Phase::Launching {
                work.process = Some(process);
            }
        });
    }

    /// A thread is about to wait for the process: from here on that thread ends it.
    pub(crate) fn waiting(&self) {
        self.change(|work| work.phase = Phase::Waiting);
    }

    /// The work is a provider turn with these variables: what it started is ended with it.
    pub(crate) fn runs_turn(&self, turn: TurnEnv) {
        self.change(|work| work.turn = Some(turn));
    }

    /// The process is gone and its report is on the way.
    pub(crate) fn reporting(&self) {
        self.change(|work| {
            work.phase = Phase::Reporting;
            work.process = None;
        });
    }

    /// Asked while waiting for the process: whether to end it now, because this process quits.
    pub(crate) fn stops(&self) -> bool {
        let stop = self.flags.end.load(Ordering::Acquire);
        if stop {
            self.flags.ended.store(true, Ordering::Release);
        }
        stop
    }

    /// Asked before a process starts, and when it could not be recorded: whether this process
    /// quits. The work then counts as ended by it.
    pub(crate) fn too_late(&self) -> bool {
        let late = {
            let held = registry();
            held.work
                .get(&self.id)
                .is_some_and(|work| held.closed_for(&work.data_dir))
        };
        if late {
            self.flags.ended.store(true, Ordering::Release);
        }
        late
    }

    /// Set once the process is to be ended, for what runs beside it.
    pub(crate) fn end_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.flags.end)
    }

    /// Whether [`Ticket::stops`] or [`Ticket::too_late`] ended it.
    pub(crate) fn ended(&self) -> bool {
        self.flags.ended.load(Ordering::Acquire)
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        registry().work.remove(&self.id);
        REGISTRY.1.notify_all();
    }
}

/// A quit under way. Dropping it leaves it running.
#[derive(Debug)]
pub struct Quit {
    thread: Option<JoinHandle<usize>>,
}

impl Quit {
    /// Wait until everything is gone: at most [`QUIT_LIMIT`], and no time when nothing ran.
    pub fn wait(self) {
        let _ = self.late();
    }

    /// [`Quit::wait`], and how many processes and provider turns the quit had to end itself,
    /// because nothing had ended them when their time was over.
    #[must_use]
    pub fn late(self) -> usize {
        // A thread that panicked has ended all it will.
        self.thread
            .and_then(|thread| thread.join().ok())
            .unwrap_or_default()
    }
}

/// The agents, reviewers, gate commands and planners this process has running for `data_dir`.
pub fn running(data_dir: &Path) -> usize {
    registry()
        .of(data_dir)
        .filter(|work| work.counted && work.phase != Phase::Reporting)
        .count()
}

/// Quit on purpose: from now on nothing starts for `data_dir`, the runs this process drives are
/// marked, and what it has running is asked to leave and killed after [`QUIT_GRACE`]. The work
/// goes on a thread of its own; this returns at once.
pub fn begin(data_dir: &Path) -> Quit {
    let idle = {
        let mut held = registry();
        held.closed
            .entry(data_dir.to_path_buf())
            .or_insert_with(|| Instant::now() + SETTLE);
        held.of(data_dir).next().is_none() && !held.drives_any(data_dir)
    };
    let data_dir = data_dir.to_path_buf();
    Quit {
        thread: (!idle).then(|| thread::spawn(move || end(&data_dir))),
    }
}

/// Let work start again for `data_dir` in this process, as a test does that stands in for the
/// next start of the app.
#[doc(hidden)]
pub fn reopen(data_dir: &Path) {
    registry().closed.remove(data_dir);
    leave_by(None);
}

/// Mark every run this process drives. The list is held meanwhile, so none of them can have
/// gone to another driver.
fn mark_driven(data_dir: &Path) {
    let store = Store::new(data_dir);
    let held = registry();
    for (_, run_id) in held.driven.values().filter(|(dir, _)| dir == data_dir) {
        // Best effort: unmarked, a lost process counts as one interruption, which a resume
        // forgets.
        let _ = store.mark_quit(run_id);
    }
}

fn end(data_dir: &Path) -> usize {
    // What is being started is recorded first, so that nothing runs without a record.
    wait_while(SETTLE, |held| held.any_in(data_dir, &[Phase::Launching]));
    // On disk before the first signal.
    mark_driven(data_dir);
    leave_by(Some(Instant::now() + QUIT_GRACE));
    for work in registry().of(data_dir) {
        work.flags.end.store(true, Ordering::Release);
    }
    let running = [Phase::Launching, Phase::Waiting];
    wait_while(QUIT_GRACE + SETTLE, |held| held.any_in(data_dir, &running));
    // Their threads did not end them in time, or their hosts did not come back. All of them
    // are killed at once and none is waited for: what follows is their one deadline. A process
    // gets the signal only while it is not reaped, a turn's only while they are proved its own.
    let (processes, turns) = registry().unended(data_dir);
    let mut late = turns.len();
    for process in processes {
        late += usize::from(process.kill_tree());
    }
    for turn in turns {
        turn.end_started();
    }
    // What an agent reported before it was asked to leave is still applied.
    wait_while(SETTLE, |held| held.of(data_dir).next().is_some());
    // Also those whose driver was taking the lock as the first marks were written.
    mark_driven(data_dir);
    late
}

#[cfg(all(test, unix))]
#[allow(clippy::expect_used, reason = "a failed expect is a failed test")]
mod tests {
    use lumen_common::proc::{GroupState, group_state, spawn_group};
    use lumen_common::testutil::{TestDir, is_pid_alive, wait_for};

    use super::*;

    /// Nothing of the test outlives it, also when it failed.
    struct Ended(std::process::Child);

    impl Drop for Ended {
        fn drop(&mut self) {
            lumen_common::proc::kill_tree(&mut self.0);
            let _ = self.0.wait();
        }
    }

    #[test]
    fn a_process_whose_thread_is_late_is_ended_by_the_quit_while_it_is_not_reaped() {
        let dir = TestDir::new("quit-late");
        // Deaf to the request, with a job in a group of its own.
        let script = "trap '' TERM; set -m; sleep 600 & echo $! > job.new; set +m; \
                      mv job.new job; while :; do sleep 0.05; done";
        let mut command = lumen_common::proc::command("/bin/sh");
        command.args(["-c", script]).current_dir(&*dir);
        let mut child = Ended(spawn_group(&mut command).expect("spawn"));
        let job = || -> Option<u32> {
            let text = std::fs::read_to_string(dir.join("job")).ok()?;
            text.trim().parse().ok()
        };
        wait_for("the job", || job().is_some());
        let job = job().expect("job");
        // First as if the thread had reaped it, so that another process may have the number.
        for reaped in [true, false] {
            let process = Unreaped::of(&child.0);
            if reaped {
                process.release();
            }
            let ticket = enter(&dir).expect("ticket");
            ticket.spawned(process);
            // The thread that waits never comes to end it.
            ticket.waiting();
            let before = Instant::now();
            begin(&dir).wait();
            assert!(before.elapsed() >= QUIT_GRACE, "its thread had its time");
            if reaped {
                assert!(matches!(child.0.try_wait(), Ok(None)), "no signal");
                assert!(is_pid_alive(job), "no signal");
            } else {
                wait_for("the process to be killed", || {
                    !matches!(child.0.try_wait(), Ok(None))
                });
            }
            drop(ticket);
            reopen(&dir);
        }
        wait_for("the job in the other group to be gone", || {
            group_state(job, None) == GroupState::Gone
        });
    }
}
