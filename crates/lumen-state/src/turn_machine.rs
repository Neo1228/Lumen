//! The chat turn as one state machine.
//!
//! A turn used to be spread over three fields that had to move together (`busy`, `streaming` and
//! the event channel), so a code path that forgot one left the UI "busy" with nothing running or
//! streaming into a message that was gone. Now the phase *owns* what belongs to it: only a live
//! turn has a channel, a cancel flag and a streaming slot, so the impossible combinations cannot
//! be built.
//!
//! ```text
//!  Idle ──start──▶ Queued ──first event──▶ Streaming ◀──approval answered── AwaitingApproval
//!   ▲  ▲              │                      │ ▲                                  ▲
//!   │  │              │                      │ └──────── approval raised ─────────┘
//!   │  │              └───────stop───────────┴──▶ Stopping ──provider ended / grace──▶ Idle
//!   │  └─ acknowledge ─ Failed ◀──provider error── (Queued | Streaming | AwaitingApproval)
//!   └──────────────── provider done ───────────────────────────────┘
//! ```
//!
//! [`transition`] is the whole table; [`TurnMachine`] applies it. Every way of starting a turn
//! (composer, CLI `ask`, the SSH remote, the CLI queue, the PWA) ends in [`TurnMachine::begin`], so
//! they cannot disagree about whether a turn may start.
//!
//! Each chat has its own machine; [`TurnRegistry`] holds them, the queue and the rules for what
//! may run side by side.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use lumen_provider::ChatEvent;

mod registry;
#[cfg(test)]
mod tests;

pub(crate) use registry::{Blocked, MAX_CONCURRENT_TURNS, TurnRegistry, folders_overlap};

/// Longest a stopped turn waits for its provider to exit. Until then the turn keeps the folder's
/// writer claim, so a command still being killed cannot overlap the next turn's writes and its
/// last file changes are still recorded. The cap only frees the app from a provider that never
/// answers the cancel.
pub(crate) const STOP_GRACE: Duration = Duration::from_secs(30);

/// The phases of a turn, without their data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PhaseKind {
    /// No turn runs.
    Idle,
    /// Accepted and sent to the provider; nothing has come back yet.
    Queued,
    /// The provider is answering.
    Streaming,
    /// A tool call waits for the user's approval; the provider is parked.
    AwaitingApproval,
    /// Cancel was requested; the provider is winding down.
    Stopping,
    /// The last turn ended in a provider error (until the next turn starts).
    Failed,
}

/// What can happen to a turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    Start,
    ProviderSpoke,
    ApprovalRaised,
    ApprovalResolved,
    Stop,
    Succeeded,
    Errored,
    Settled,
    Acknowledge,
}

/// The transition table: the phase after `event`, or `None` when the event is not allowed there.
pub(crate) fn transition(from: PhaseKind, event: Event) -> Option<PhaseKind> {
    use Event::{
        Acknowledge, ApprovalRaised, ApprovalResolved, Errored, ProviderSpoke, Settled, Start,
        Stop, Succeeded,
    };
    use PhaseKind::{AwaitingApproval, Failed, Idle, Queued, Stopping, Streaming};
    Some(match (from, event) {
        (Idle | Failed, Start) => Queued,
        (Queued | Streaming, ProviderSpoke) => Streaming,
        (Queued | Streaming, ApprovalRaised) => AwaitingApproval,
        (AwaitingApproval, ApprovalResolved) => Streaming,
        (Queued | Streaming | AwaitingApproval, Stop) => Stopping,
        (Queued | Streaming | AwaitingApproval | Stopping, Succeeded) => Idle,
        (Queued | Streaming | AwaitingApproval, Errored) => Failed,
        (Stopping, Errored | Settled) => Idle,
        (Failed, Acknowledge) => Idle,
        _ => return None,
    })
}

/// A started turn: the provider's event stream, the flag that cancels it and the message it fills.
pub(crate) struct Run {
    /// Process-unique turn id; approvals this turn raises are owned by it.
    pub(crate) id: u64,
    /// `None` for a turn with no provider behind it (a scene painted for a screenshot).
    pub(crate) rx: Option<Receiver<ChatEvent>>,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) started: Instant,
    /// When the provider was last heard from, or the user answered it.
    pub(crate) progressed: Instant,
    /// The last whole second of running time the screen was told about.
    pub(crate) shown_secs: u64,
    /// The workspace the turn runs in (its completion notice names it even if the user moved on).
    pub(crate) cwd: PathBuf,
    /// The folder as one writer owns it: canonical, or the host and path of a remote turn.
    pub(crate) folder: PathBuf,
    /// Whether the turn may change files (plan turns only read).
    pub(crate) writes: bool,
    /// The provider and model answering (the selection may change while it runs).
    pub(crate) provider: String,
    pub(crate) model: String,
    /// Index of the reply being streamed, in the messages of the machine's own session.
    pub(crate) message: usize,
    /// The turn was joined again after a restart: its agent reports it from the start.
    pub(crate) joined: bool,
    /// Calls of a joined turn that had ended before this run: the ledger already has them.
    pub(crate) ended_calls: Vec<String>,
    /// The reply still shows the text, or the reasoning, the replay is about to repeat.
    pub(crate) stale_text: bool,
    pub(crate) stale_thought: bool,
}

impl Run {
    pub(crate) fn new(
        rx: Option<Receiver<ChatEvent>>,
        cancel: Arc<AtomicBool>,
        cwd: PathBuf,
        message: usize,
    ) -> Self {
        Self {
            id: 0,
            rx,
            cancel,
            started: Instant::now(),
            progressed: Instant::now(),
            shown_secs: 0,
            folder: cwd.clone(),
            cwd,
            writes: true,
            provider: String::new(),
            model: String::new(),
            message,
            joined: false,
            ended_calls: Vec::new(),
            stale_text: false,
            stale_thought: false,
        }
    }
}

enum Phase {
    Idle,
    Queued(Run),
    Streaming(Run),
    AwaitingApproval(Run),
    Stopping { run: Run, since: Instant },
    Failed(String),
}

/// What stopping a turn hands back.
#[derive(Debug)]
pub(crate) struct Stopped {
    /// The reply that was streaming, which the caller marks as stopped.
    pub(crate) message: usize,
}

/// Why a turn could not start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// A turn is running.
    Busy,
    /// The previous turn is still winding down.
    Stopping,
}

/// One chat's turn phase.
pub(crate) struct TurnMachine {
    phase: Phase,
}

impl Default for TurnMachine {
    fn default() -> Self {
        Self { phase: Phase::Idle }
    }
}

impl std::fmt::Debug for TurnMachine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TurnMachine")
            .field("phase", &self.kind())
            .finish()
    }
}

impl TurnMachine {
    pub(crate) fn kind(&self) -> PhaseKind {
        match self.phase {
            Phase::Idle => PhaseKind::Idle,
            Phase::Queued(_) => PhaseKind::Queued,
            Phase::Streaming(_) => PhaseKind::Streaming,
            Phase::AwaitingApproval(_) => PhaseKind::AwaitingApproval,
            Phase::Stopping { .. } => PhaseKind::Stopping,
            Phase::Failed(_) => PhaseKind::Failed,
        }
    }

    /// A turn is running (the composer shows Stop, session switches stop it first).
    pub(crate) fn busy(&self) -> bool {
        matches!(
            self.phase,
            Phase::Queued(_) | Phase::Streaming(_) | Phase::AwaitingApproval(_)
        )
    }

    /// Whether a new turn may start now.
    pub(crate) fn admits(&self) -> Result<(), Refusal> {
        match (transition(self.kind(), Event::Start), self.kind()) {
            (Some(_), _) => Ok(()),
            (None, PhaseKind::Stopping) => Err(Refusal::Stopping),
            (None, _) => Err(Refusal::Busy),
        }
    }

    fn run(&self) -> Option<&Run> {
        match &self.phase {
            Phase::Queued(run) | Phase::Streaming(run) | Phase::AwaitingApproval(run) => Some(run),
            Phase::Stopping { run, .. } => Some(run),
            Phase::Idle | Phase::Failed(_) => None,
        }
    }

    fn run_mut(&mut self) -> Option<&mut Run> {
        match &mut self.phase {
            Phase::Queued(run) | Phase::Streaming(run) | Phase::AwaitingApproval(run) => Some(run),
            Phase::Stopping { run, .. } => Some(run),
            Phase::Idle | Phase::Failed(_) => None,
        }
    }

    /// Whether the reply's old text (or reasoning, with `thought`) must go before the first
    /// replayed one is added. True once.
    pub(crate) fn take_stale(&mut self, thought: bool) -> bool {
        self.run_mut().is_some_and(|run| {
            std::mem::take(if thought {
                &mut run.stale_thought
            } else {
                &mut run.stale_text
            })
        })
    }

    /// The index of the reply being streamed. Only a running turn has one.
    pub(crate) fn slot(&self) -> Option<usize> {
        if self.busy() {
            self.run().map(|run| run.message)
        } else {
            None
        }
    }

    pub(crate) fn started(&self) -> Option<Instant> {
        self.run().map(|run| run.started)
    }

    pub(crate) fn progressed(&self) -> Option<Instant> {
        self.run().map(|run| run.progressed)
    }

    /// Scenes and tests show a turn that has been quiet for a while.
    pub(crate) fn backdate_progress(&mut self, by: Duration) {
        if let Some(run) = self.run_mut() {
            run.progressed = run.progressed.checked_sub(by).unwrap_or(run.progressed);
        }
    }

    /// The turn's run, while running or winding down.
    pub(crate) fn current(&self) -> Option<&Run> {
        self.run()
    }

    /// Scenes show a turn that has already run for a while.
    pub(crate) fn backdate(&mut self, by: Duration) {
        if let Some(run) = self.run_mut() {
            run.started = run.started.checked_sub(by).unwrap_or(run.started);
        }
    }

    /// True once per second of a running turn, so its elapsed time repaints while nothing streams.
    pub(crate) fn tick_second(&mut self, now: Instant) -> bool {
        if !self.busy() {
            return false;
        }
        let Some(run) = self.run_mut() else {
            return false;
        };
        let secs = now.saturating_duration_since(run.started).as_secs();
        let changed = secs != run.shown_secs;
        run.shown_secs = secs;
        changed
    }

    /// The provider error that ended the last turn, until the next turn starts.
    pub(crate) fn failure(&self) -> Option<&str> {
        match &self.phase {
            Phase::Failed(message) => Some(message),
            _ => None,
        }
    }

    fn step(&mut self, event: Event) -> bool {
        transition(self.kind(), event).is_some()
    }

    /// Start a turn (`Idle`/`Failed` -> `Queued`).
    pub(crate) fn begin(&mut self, run: Run) -> Result<(), Refusal> {
        self.admits()?;
        self.phase = Phase::Queued(run);
        Ok(())
    }

    /// Take the event stream out to drain it; give it back with [`TurnMachine::restore_rx`].
    pub(crate) fn take_rx(&mut self) -> Option<Receiver<ChatEvent>> {
        self.run_mut().and_then(|run| run.rx.take())
    }

    pub(crate) fn restore_rx(&mut self, rx: Receiver<ChatEvent>) {
        if let Some(run) = self.run_mut() {
            run.rx = Some(rx);
        }
    }

    /// The provider said something (`Queued` -> `Streaming`).
    pub(crate) fn provider_spoke(&mut self) {
        if let Some(run) = self.run_mut() {
            run.progressed = Instant::now();
        }
        if matches!(self.phase, Phase::Queued(_))
            && self.step(Event::ProviderSpoke)
            && let Phase::Queued(run) = std::mem::replace(&mut self.phase, Phase::Idle)
        {
            self.phase = Phase::Streaming(run);
        }
    }

    /// Follow the approval gate: `pending` is true while a tool call of this turn waits for the user.
    /// True when the phase changed.
    pub(crate) fn sync_approval(&mut self, pending: bool) -> bool {
        let event = if pending {
            Event::ApprovalRaised
        } else {
            Event::ApprovalResolved
        };
        if !self.step(event) {
            return false;
        }
        self.phase = match std::mem::replace(&mut self.phase, Phase::Idle) {
            Phase::Queued(run) | Phase::Streaming(run) if pending => Phase::AwaitingApproval(run),
            Phase::AwaitingApproval(mut run) => {
                // The wait was the user's, not the provider's silence.
                run.progressed = Instant::now();
                Phase::Streaming(run)
            }
            other => other,
        };
        true
    }

    /// Cancel the running turn (`-> Stopping`): the cancel flag is set, the streaming slot is
    /// handed back (the caller marks that reply stopped) and the channel stays to be drained
    /// until the provider ends. `None` when no turn runs.
    pub(crate) fn request_stop(&mut self, now: Instant) -> Option<Stopped> {
        if !self.step(Event::Stop) {
            return None;
        }
        let (Phase::Queued(run) | Phase::Streaming(run) | Phase::AwaitingApproval(run)) =
            std::mem::replace(&mut self.phase, Phase::Idle)
        else {
            return None;
        };
        run.cancel.store(true, Ordering::SeqCst);
        let message = run.message;
        self.phase = Phase::Stopping { run, since: now };
        Some(Stopped { message })
    }

    /// Drain a stopping turn's channel into `late` and leave `Stopping` once the provider has
    /// ended (or the grace period is over). True when the phase changed.
    pub(crate) fn poll_stopping(&mut self, now: Instant, late: &mut Vec<ChatEvent>) -> bool {
        let Phase::Stopping { run, since } = &mut self.phase else {
            return false;
        };
        let mut ended = now.saturating_duration_since(*since) >= STOP_GRACE;
        match run.rx.as_ref() {
            None => ended = true,
            Some(rx) => loop {
                match rx.try_recv() {
                    Ok(ChatEvent::Done { .. } | ChatEvent::Error(_)) => {
                        ended = true;
                        break;
                    }
                    Ok(event) => late.push(event),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        ended = true;
                        break;
                    }
                }
            },
        }
        if ended && self.step(Event::Settled) {
            self.phase = Phase::Idle;
            return true;
        }
        false
    }

    /// The provider finished. `Ok` -> `Idle`; `Err(message)` -> `Failed` (a turn that was
    /// already stopping just ends). Hands back the run so the caller can read its slot and
    /// workspace.
    pub(crate) fn finish(&mut self, outcome: Result<(), String>) -> Option<Run> {
        let event = if outcome.is_ok() {
            Event::Succeeded
        } else {
            Event::Errored
        };
        let next = transition(self.kind(), event)?;
        let (run, failed) = match std::mem::replace(&mut self.phase, Phase::Idle) {
            Phase::Queued(run) | Phase::Streaming(run) | Phase::AwaitingApproval(run) => {
                (run, next == PhaseKind::Failed)
            }
            Phase::Stopping { run, .. } => (run, false),
            other => {
                self.phase = other;
                return None;
            }
        };
        if let (true, Err(message)) = (failed, outcome) {
            self.phase = Phase::Failed(message);
        }
        Some(run)
    }

    /// Acknowledge a failed turn (`Failed` -> `Idle`).
    pub(crate) fn acknowledge(&mut self) {
        if self.step(Event::Acknowledge) {
            self.phase = Phase::Idle;
        }
    }

    /// Drop whatever runs, without waiting: the process is exiting or the session is gone. The one
    /// way out of any phase that is not in the table; hands back the run to read what streamed.
    pub(crate) fn abort(&mut self) -> Option<Run> {
        match std::mem::replace(&mut self.phase, Phase::Idle) {
            Phase::Queued(run) | Phase::Streaming(run) | Phase::AwaitingApproval(run) => {
                run.cancel.store(true, Ordering::SeqCst);
                Some(run)
            }
            Phase::Stopping { run, .. } => Some(run),
            Phase::Idle | Phase::Failed(_) => None,
        }
    }
}

#[cfg(test)]
impl TurnMachine {
    /// The running turn's cancel flag.
    pub(crate) fn cancel_flag(&self) -> Option<Arc<AtomicBool>> {
        self.run().map(|run| Arc::clone(&run.cancel))
    }
}

#[cfg(test)]
impl crate::State {
    /// The on-screen chat's machine phase (idle when it has none).
    pub(crate) fn turn_kind(&self) -> PhaseKind {
        self.chat
            .turn
            .chat(&self.active_session_id())
            .map_or(PhaseKind::Idle, TurnMachine::kind)
    }

    /// The owner of the approvals the on-screen chat's turn raises.
    pub(crate) fn turn_owner(&self) -> crate::approvals::Owner {
        let id = self
            .chat
            .turn
            .chat(&self.active_session_id())
            .and_then(TurnMachine::current)
            .map_or(0, |run| run.id);
        crate::approvals::Owner::Turn(id)
    }

    pub(crate) fn turn_cancel_flag(&self) -> Arc<AtomicBool> {
        let id = self.active_session_id();
        self.chat
            .turn
            .chat(&id)
            .and_then(TurnMachine::cancel_flag)
            .unwrap_or_default()
    }

    /// Put the machine into a running turn that streams into `slot` and reads `rx` (tests that
    /// script a provider with their own channel).
    pub(crate) fn script_turn(&mut self, slot: (usize, usize), rx: Receiver<ChatEvent>) {
        let id = self.chats.sessions[slot.0].id.clone();
        self.chat.turn.abort(&id);
        let mut run = Run::new(
            Some(rx),
            Arc::new(AtomicBool::new(false)),
            self.ws.cwd.clone(),
            slot.1,
        );
        run.id = self.chat.turn.next_id();
        let _ = self.chat.turn.begin(&id, run);
    }
}
