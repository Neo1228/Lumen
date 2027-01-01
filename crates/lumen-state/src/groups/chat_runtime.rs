//! Running turns, approvals, checkpoints, spend and todos.

use lumen_provider::todo::TodoItem;
use std::path::Path;
use std::path::PathBuf;
use std::time::SystemTime;

use crate::agent_detach;
use crate::approvals::ApprovalMode;
use crate::approvals::ApprovalState;
use crate::checkpoints;
use crate::context_info;
use crate::evidence;
use crate::spend_limit;
use crate::turn_machine::TurnRegistry;

/// Running turns, approvals, checkpoints, spend and todos.
pub(crate) struct ChatRuntime {
    pub(crate) approval_mode: ApprovalMode,
    /// Nobody can answer a card in this process (`lumen ask`, a remote turn whose client shows
    /// none): a question under `deny` is refused at once.
    pub(crate) unattended: bool,
    /// False in a process that was opened to start no agent.
    pub(crate) starts_agents: bool,
    /// The evidence ledger: what each chat ran, changed and spent.
    pub(crate) evidence: evidence::EvidenceState,
    pub(crate) held_wait: Option<agent_detach::HeldWait>,
    pub(crate) spend: spend_limit::SpendPause,
    /// Context accounting cache, project memory cache and the manual compaction flag.
    pub(crate) context: context_info::ContextState,
    /// The workspace todo list shown above the composer.
    todos: Vec<TodoItem>,
    todos_stamp: Option<(PathBuf, Option<SystemTime>)>,
    pub(crate) approval: ApprovalState,
    /// Per-turn file checkpoints and pending file restore.
    pub(crate) checkpoints: checkpoints::CheckpointState,
    pub(crate) turn: TurnRegistry,
}

impl ChatRuntime {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            approval_mode: ApprovalMode::Ask,
            unattended: false,
            starts_agents: true,
            evidence: evidence::EvidenceState::new(data_dir),
            held_wait: None,
            spend: spend_limit::SpendPause::default(),
            context: context_info::ContextState::default(),
            todos: Vec::new(),
            todos_stamp: None,
            approval: ApprovalState::new(),
            checkpoints: checkpoints::CheckpointState::new(data_dir),
            turn: TurnRegistry::default(),
        }
    }

    pub(crate) fn todos(&self) -> &[TodoItem] {
        &self.todos
    }

    /// Whether the todo list was already read from `workspace` at this file time.
    pub(crate) fn todos_loaded(&self, workspace: &Path, stamp: Option<SystemTime>) -> bool {
        self.todos_stamp
            .as_ref()
            .is_some_and(|(path, at)| path == workspace && *at == stamp)
    }

    /// Show `items`, remembering where and when they were read; true when the list changed.
    pub(crate) fn load_todos(
        &mut self,
        workspace: PathBuf,
        stamp: Option<SystemTime>,
        items: Vec<TodoItem>,
    ) -> bool {
        let changed = items != self.todos;
        self.todos = items;
        self.todos_stamp = Some((workspace, stamp));
        changed
    }

    /// Force a reload on the next tick.
    pub(crate) fn invalidate_todos(&mut self) {
        self.todos_stamp = None;
    }
}
