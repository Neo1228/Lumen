//! Every chat's turn, the prompts waiting behind them, and what may run side by side.
//!
//! Chats run independently, with two limits: one writing turn per folder (two agents editing the
//! same checkout corrupt each other's work), and a cap on how many turns run at once.

use super::{BTreeMap, Path, PhaseKind, Refusal, Run, TurnMachine, VecDeque};
use crate::chat::PendingPrompt;
use crate::status::StatusMessage;

/// Turns that may run at once.
pub(crate) const MAX_CONCURRENT_TURNS: usize = 3;

/// Whether writers in `a` and `b` share files: one folder holds the other and no separate checkout
/// (a `.git` of its own, as a nested worktree has) lies between them.
pub(crate) fn folders_overlap(a: &Path, b: &Path) -> bool {
    let (inner, outer) = if a.starts_with(b) {
        (a, b)
    } else if b.starts_with(a) {
        (b, a)
    } else {
        return false;
    };
    !inner
        .ancestors()
        .take_while(|dir| *dir != outer)
        .any(|dir| dir.join(".git").exists())
}

/// Why a chat cannot start a turn now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Blocked {
    /// The chat's own turn is running.
    Busy,
    /// The chat's previous turn is still winding down.
    Stopping,
    /// The named chat (session id) is writing in the same folder.
    Folder(String),
    /// [`MAX_CONCURRENT_TURNS`] turns are running.
    Full,
    /// This process was opened to start no agent.
    NoAgent,
}

/// The per-chat turn machines and the queue.
#[derive(Default)]
pub(crate) struct TurnRegistry {
    /// Keyed by session id; a chat with no turn and no failure has no entry.
    chats: BTreeMap<String, TurnMachine>,
    /// Prompts that arrived while their chat could not start (composer, CLI queue, PWA); the
    /// oldest goes first.
    pub(crate) queue: VecDeque<PendingPrompt>,
    last_id: u64,
    /// The status line a turn last put up, and its chat: it leaves the screen with the chat.
    pub(crate) status_line: Option<(String, StatusMessage)>,
}

impl TurnRegistry {
    pub(crate) fn next_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }

    pub(crate) fn chat(&self, session: &str) -> Option<&TurnMachine> {
        self.chats.get(session)
    }

    pub(crate) fn chat_mut(&mut self, session: &str) -> Option<&mut TurnMachine> {
        self.chats.get_mut(session)
    }

    /// Any turn is running.
    pub(crate) fn busy(&self) -> bool {
        self.chats.values().any(TurnMachine::busy)
    }

    /// `session`'s turn is running.
    pub(crate) fn busy_in(&self, session: &str) -> bool {
        self.chat(session).is_some_and(TurnMachine::busy)
    }

    /// The running turns, by session id.
    pub(crate) fn running(&self) -> impl Iterator<Item = (&str, &Run)> {
        self.chats
            .iter()
            .filter(|(_, machine)| machine.busy())
            .filter_map(|(id, machine)| machine.current().map(|run| (id.as_str(), run)))
    }

    /// Session ids with a machine (running, winding down or failed).
    pub(crate) fn sessions(&self) -> Vec<String> {
        self.chats.keys().cloned().collect()
    }

    /// The run of turn `id`, with the session it belongs to.
    pub(crate) fn turn(&self, id: u64) -> Option<(&str, &Run)> {
        self.running().find(|(_, run)| run.id == id)
    }

    /// The other chat writing in `folder`, if any. A stopping turn still counts: its cancelled
    /// tool call may not have ended.
    pub(crate) fn writer_of(&self, folder: &Path, except: &str) -> Option<&str> {
        self.chats
            .iter()
            .filter(|(id, _)| id.as_str() != except)
            .find(|(_, machine)| {
                machine
                    .current()
                    .is_some_and(|run| run.writes && folders_overlap(&run.folder, folder))
            })
            .map(|(id, _)| id.as_str())
    }

    /// Whether a turn may start in `session` now, working in `folder`.
    pub(crate) fn admits(&self, session: &str, folder: &Path, writes: bool) -> Result<(), Blocked> {
        match self.chat(session).map(TurnMachine::admits) {
            Some(Err(Refusal::Busy)) => return Err(Blocked::Busy),
            Some(Err(Refusal::Stopping)) => return Err(Blocked::Stopping),
            Some(Ok(())) | None => {}
        }
        if writes && let Some(other) = self.writer_of(folder, session) {
            return Err(Blocked::Folder(other.to_owned()));
        }
        if self.running().count() >= MAX_CONCURRENT_TURNS {
            return Err(Blocked::Full);
        }
        Ok(())
    }

    /// Start a turn in `session`.
    pub(crate) fn begin(&mut self, session: &str, run: Run) -> Result<(), Blocked> {
        self.admits(session, &run.folder, run.writes)?;
        let machine = self.chats.entry(session.to_owned()).or_default();
        machine.begin(run).map_err(|refusal| match refusal {
            Refusal::Busy => Blocked::Busy,
            Refusal::Stopping => Blocked::Stopping,
        })
    }

    /// Drop `session`'s turn without waiting (the process is exiting).
    pub(crate) fn abort(&mut self, session: &str) -> Option<Run> {
        let run = self.chats.get_mut(session).and_then(TurnMachine::abort);
        self.prune();
        run
    }

    /// Forget machines with nothing left to say.
    pub(crate) fn prune(&mut self) {
        self.chats
            .retain(|_, machine| machine.kind() != PhaseKind::Idle);
    }
}
