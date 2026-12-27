//! What the chats are doing: which turns run, where each writes, and whether another may start.

use std::path::{Path, PathBuf};

use lumen_provider::HarnessMode;

use crate::State;
use crate::i18n::Arg;
use crate::status::StatusMessage;
use crate::turn_machine::{Blocked, MAX_CONCURRENT_TURNS, folders_overlap};
use crate::util::shorten;

impl State {
    /// The id of the chat on screen (empty when there is none).
    pub(crate) fn active_session_id(&self) -> String {
        self.active_session()
            .map(|session| session.id.clone())
            .unwrap_or_default()
    }

    pub(crate) fn session_position(&self, id: &str) -> Option<usize> {
        self.sessions.iter().position(|session| session.id == id)
    }

    /// Whether chat `id` is the one on screen.
    pub(crate) fn session_on_screen(&self, id: &str) -> bool {
        self.active_session()
            .is_some_and(|session| session.id == id)
    }

    /// `(session index, message index)` of the reply chat `id`'s running turn streams.
    pub(crate) fn turn_slot(&self, id: &str) -> Option<(usize, usize)> {
        let message = self.turn.chat(id)?.slot()?;
        Some((self.session_position(id)?, message))
    }

    /// A turn is running and streams into the chat on screen.
    #[must_use]
    pub fn turn_is_here(&self) -> bool {
        self.active_session()
            .is_some_and(|session| self.turn.busy_in(&session.id))
    }

    /// The title of another chat whose turn is running, while the one on screen is idle.
    #[must_use]
    pub fn turn_elsewhere(&self) -> Option<&str> {
        if self.turn_is_here() {
            return None;
        }
        let (id, _) = self.turn.running().next()?;
        self.chat_title(id)
    }

    pub(crate) fn chat_title(&self, id: &str) -> Option<&str> {
        self.sessions
            .iter()
            .find(|session| session.id == id)
            .map(|session| session.title.as_str())
    }

    /// Stop the running turn only when it writes into the chat on screen.
    pub(crate) fn stop_turn_here(&mut self) {
        if self.turn_is_here() {
            self.stop();
        }
    }

    /// Where chat `id`'s turns run: the folder it last ran in while that exists, else the open one.
    pub(crate) fn turn_folder(&self, id: &str) -> PathBuf {
        self.session_home(id)
            .map(PathBuf::from)
            .filter(|home| home.is_dir())
            .unwrap_or_else(|| self.cwd.clone())
    }

    /// The folder a turn of chat `id` writes into, as one writer owns it: the host and path for a
    /// chat that runs remotely, else the canonical local folder (`folder`, or the open one).
    pub(crate) fn writer_folder(&self, id: &str, folder: Option<&Path>) -> PathBuf {
        if let Some(chat) = self.remote_chat(id) {
            return PathBuf::from(format!("ssh:{}:{}", chat.label, chat.workspace));
        }
        let local = match self.bots.chat_binding_for(id) {
            Some((cwd, _)) => cwd,
            None => folder.map_or_else(|| self.turn_folder(id), Path::to_path_buf),
        };
        lumen_common::paths::canonicalize(&local).unwrap_or(local)
    }

    /// Whether a turn started now could change files (plan turns only read).
    pub(crate) fn turn_writes(&self) -> bool {
        self.mode != HarnessMode::Plan
    }

    /// Whether chat `id` may start a turn now, working in `folder` (default: the open one).
    pub(crate) fn turn_admission(&self, id: &str, folder: Option<&Path>) -> Result<(), Blocked> {
        // Nothing runs: skip the filesystem lookup, the composer asks every frame.
        let agent_writes = self
            .agents
            .iter()
            .any(|run| run.status.is_active() && run.writes_in.is_some());
        if self.turn.sessions().is_empty() && !agent_writes {
            return Ok(());
        }
        let folder = self.writer_folder(id, folder);
        let writes = self.turn_writes();
        let admitted = self.turn.admits(id, &folder, writes);
        if matches!(admitted, Err(Blocked::Busy | Blocked::Stopping)) || !writes {
            return admitted;
        }
        match self.folder_writer(&folder, id) {
            Some(other) => Err(Blocked::Folder(other)),
            None => admitted,
        }
    }

    /// The other chat writing in `folder`, through its turn or one of its subagents.
    pub(crate) fn folder_writer(&self, folder: &Path, except: &str) -> Option<String> {
        if let Some(chat) = self.turn.writer_of(folder, except) {
            return Some(chat.to_owned());
        }
        // A turn in a task can write in every repository of it.
        if let Some(chat) = self
            .task_extra_roots(folder)
            .iter()
            .find_map(|root| self.turn.writer_of(root, except))
        {
            return Some(chat.to_owned());
        }
        self.agents
            .iter()
            .filter(|run| {
                run.status.is_active()
                    && run
                        .writes_in
                        .as_deref()
                        .is_some_and(|writes| folders_overlap(writes, folder))
            })
            .filter_map(|run| self.agent_sessions.get(&run.id))
            .find(|chat| chat.as_str() != except)
            .cloned()
    }

    /// Why a queued prompt of chat `id` has to wait, as a status sentence; `None` when it only
    /// waits for its own chat.
    pub(crate) fn blocked_reason(&self, blocked: &Blocked) -> Option<String> {
        match blocked {
            Blocked::Folder(other) => Some(crate::i18n::tr_args(
                "state.msg.queued_after_chat",
                &[(
                    "title",
                    Arg::Str(&shorten(self.chat_title(other).unwrap_or_default(), 42)),
                )],
            )),
            Blocked::Full => Some(crate::i18n::tr_args(
                "state.msg.queued_turn_cap",
                &[("n", Arg::Usize(MAX_CONCURRENT_TURNS))],
            )),
            Blocked::Busy | Blocked::Stopping => None,
        }
    }

    /// Show why chat `id` cannot start a turn now; true when it cannot.
    pub(crate) fn refuse_new_turn(&mut self, id: &str, folder: Option<&Path>) -> bool {
        if self.context.compacting {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.compacting_context"));
            return true;
        }
        let Err(blocked) = self.turn_admission(id, folder) else {
            return false;
        };
        let text = self.blocked_reason(&blocked).unwrap_or_else(|| {
            crate::i18n::tr(match blocked {
                Blocked::Stopping => "state.msg.stopping_the_previous_turn",
                _ => "state.msg.busy_press_esc_or_stop_first",
            })
        });
        self.status = StatusMessage::info(text);
        true
    }
}
