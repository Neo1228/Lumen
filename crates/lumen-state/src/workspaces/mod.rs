//! Workspace navigation: the worktree list in the sidebar, the "new workspace" and cleanup
//! dialogs, the ports panel, quick commands, status-bar blame and the tab-strip actions.
//!
//! One `State::ws.nav` value holds all of it. Background work (scans, creation, removal, blame)
//! runs on workers and lands in [`State::poll_nav`], called from `tick`. Nothing scans until the
//! desktop app turns it on ([`State::desktop`]), so headless runs and tests stay quiet.

use lumen_integrations::links::LinkedItem;

mod add_repo;
mod blame;
mod board;
pub(crate) mod cleanup;
mod create;
pub(crate) mod dialog;
mod lineage;
pub(crate) use lineage::is_project_root;
mod auto_archive;
mod link;
pub use self::link::linked_branch_name;
pub(crate) mod list;
mod menu;
mod new_tab;
pub(crate) mod port_forward;
mod ports;
mod pr;
mod prefs;
mod quick;
mod run;
mod scene;
mod scene_workspace;
pub(crate) use scene_workspace::scene_git;
mod setup_guide;
mod tab_ops;
mod task;
#[cfg(test)]
mod task_tests;
#[cfg(test)]
mod tests;

use std::path::Path;

use lumen_input::KeyInput;

pub use self::add_repo::{
    ADD_REPO_ACTIONS, AddRepoField, AddRepoStep, AddRepoView, looks_like_git_url,
    parse_clone_progress, repo_name_from_url,
};
pub use self::board::{BOARD_VISIBLE_ROWS, BoardRowView, BoardView};
pub use self::cleanup::{
    CLEANUP_IDLE_DAYS, CLEANUP_ROWS, CleanupFilter, CleanupOutcome, CleanupPhase, CleanupResult,
    CleanupRowView, CleanupView, EvidenceTag, EvidenceTone,
};
pub use self::create::{
    AlsoProject, CreateField, FieldView, NewWorkspaceView, SourceTab, WorkspaceAgent,
};
pub use self::dialog::NavOverlay;
pub use self::list::{
    AgentMark, AgentMarkState, GroupBy, RowOverlap, SortBy, ViewFilter, WORKSPACE_CARD_AGENT_H,
    WORKSPACE_CARD_GAP, WORKSPACE_CARD_REVIEW_H, WORKSPACE_CARD_SINGLE_H, WORKSPACE_GROUP_H,
    WORKSPACE_HEADER_H, WORKSPACE_NOTE_H, WORKSPACE_ROW_H, WorkspaceGroupView, WorkspaceLine,
    WorkspaceListView, WorkspaceRowView, WorkspaceSection, card_height, row_height, row_two_line,
};
pub use self::new_tab::{NewTabAction, NewTabRow, NewTabRowKind, NewTabSubRow};
pub use self::ports::PortView;
pub use self::pr::WorkspacePr;
pub use self::prefs::{HiddenKind, SidebarSection, hidden_kind_for, set_hidden_kind};
pub use self::quick::{
    MAX_QUICK_COMMANDS, QuickAction, QuickCommand, QuickField, QuickManageView, QuickScope,
};
pub use self::setup_guide::{SetupAction, SetupGuideView, SetupMilestone, SetupStepView};
pub use self::tab_ops::TabAction;
pub use self::task::{
    TaskAction, TaskConfirmView, TaskGroupView, TaskMemberView, TaskNote, TaskRowView,
};

/// Look up one issue or pull request from the forge of `root` for the workspace dialogs and CLI.
///
/// # Errors
///
/// Returns a short message for the caller.
pub fn fetch_linked_item(root: &Path, raw: &str) -> Result<LinkedItem, String> {
    lumen_integrations::links::fetch_link(root, raw)
}
use crate::State;

/// Everything the workspace/tab features keep.
#[derive(Debug)]
pub(crate) struct NavState {
    /// Scans and polls run only while this is set (the desktop app sets it).
    pub(crate) live: bool,
    pub(crate) overlay: NavOverlay,
    pub(crate) dir: std::path::PathBuf,
    list: list::ListState,
    pr: pr::PrCache,
    pub(crate) create: create::CreateState,
    cleanup: cleanup::CleanupState,
    pub(crate) add_repo: add_repo::AddRepoState,
    pub(crate) tasks: task::TaskState,
    pub(crate) setup: setup_guide::SetupState,
    ports: ports::PortsState,
    pub(crate) quick: quick::QuickState,
    blame: blame::BlameState,
    /// The workspace board's prompt field, cursor, focus and error.
    pub(crate) board: board::BoardState,
    /// The new-tab popover's field, cursor, submenu and anchor.
    pub(crate) new_tab: new_tab::NewTabState,
    /// The last sampled resource snapshot of the status bar's resource popover.
    pub(crate) resources: crate::status_bar::ResourceSnapshot,
    pub(crate) resource_usage: crate::status_bar::ResourceUsage,
}

impl NavState {
    pub(crate) fn new(data_dir: &Path) -> Self {
        let list = list::ListState::with_prefs(prefs::load(data_dir));
        Self {
            live: false,
            overlay: NavOverlay::None,
            dir: data_dir.to_path_buf(),
            list,
            pr: pr::PrCache::default(),
            create: create::CreateState::default(),
            cleanup: cleanup::CleanupState::default(),
            add_repo: add_repo::AddRepoState::default(),
            tasks: task::TaskState::load(data_dir),
            setup: setup_guide::SetupState::default(),
            ports: ports::PortsState::default(),
            quick: quick::QuickState::load(data_dir),
            blame: blame::BlameState::default(),
            board: board::BoardState::default(),
            new_tab: new_tab::NewTabState::default(),
            resources: crate::status_bar::ResourceSnapshot::default(),
            resource_usage: crate::status_bar::ResourceUsage::default(),
        }
    }
}

impl State {
    /// Start the background scans (the desktop app; headless runs never call this).
    pub(crate) fn enable_nav_scans(&mut self) {
        self.ws.nav.live = true;
    }

    pub fn nav_overlay(&self) -> NavOverlay {
        self.ws.nav.overlay
    }

    pub fn nav_overlay_open(&self) -> bool {
        self.ws.nav.overlay != NavOverlay::None
    }

    pub fn close_nav_overlay(&mut self) {
        self.ws.nav.overlay = NavOverlay::None;
    }

    /// Keys while an overlay is open. True when the key was consumed (always, while one is open).
    pub(crate) fn nav_key(&mut self, key: &KeyInput) -> bool {
        match self.ws.nav.overlay {
            NavOverlay::None => return false,
            NavOverlay::NewWorkspace => self.new_workspace_key(key),
            NavOverlay::TaskGroup => self.task_key(key),
            NavOverlay::Cleanup => self.cleanup_key(key),
            NavOverlay::AddRepo => self.add_repo_key(key),
            NavOverlay::SetupGuide => self.setup_guide_key(key),
            NavOverlay::QuickMenu | NavOverlay::QuickManage => self.quick_key(key),
            NavOverlay::Ports => self.ports_key(key),
            NavOverlay::Usage => {
                if matches!(key, KeyInput::Escape) {
                    self.close_nav_overlay();
                }
            }
            NavOverlay::NewTab => self.new_tab_key(key),
            NavOverlay::Caffeinate
            | NavOverlay::Accounts
            | NavOverlay::Attention
            | NavOverlay::Resources
            | NavOverlay::Ssh => {
                if matches!(key, KeyInput::Escape) {
                    self.close_nav_overlay();
                }
            }
            NavOverlay::Board => self.board_key(key),
        }
        true
    }

    /// Keyboard focus moved onto a workspace dialog control: keep the dialog's own field focus
    /// in step so typing, arrows and Enter act on the control the focus ring shows.
    pub(crate) fn nav_focus_key_changed(&mut self, key: Option<&str>) {
        let Some(key) = key else {
            return;
        };
        match self.ws.nav.overlay {
            NavOverlay::NewWorkspace => {
                let field = if key.ends_with("newws.repo") {
                    Some(CreateField::Repo)
                } else if key.ends_with("newws.link") {
                    Some(CreateField::Link)
                } else if key.ends_with("newws.name") {
                    Some(CreateField::Name)
                } else if key.ends_with("newws.branch") {
                    Some(CreateField::Branch)
                } else if key.ends_with("newws.base") {
                    Some(CreateField::Base)
                } else if key.ends_with("newws.prompt") {
                    Some(CreateField::Prompt)
                } else if key.ends_with("newws.queue") {
                    Some(CreateField::Queue)
                } else if key.ends_with("newws.sparse") {
                    Some(CreateField::Sparse)
                } else if key.ends_with("newws.setup") {
                    Some(CreateField::Setup)
                } else {
                    None
                };
                if let Some(field) = field {
                    self.ws.nav.create.focus = field;
                }
            }
            NavOverlay::Board => {
                self.ws.nav.board.rows_focus = !key.ends_with("board.prompt");
                // Tab onto a row (or its ⋯) moves the board cursor there, so the prompt
                // label and the single-key actions name the row the ring is on.
                if let Some(index) = key
                    .strip_prefix("board.row.")
                    .or_else(|| key.strip_prefix("board.more."))
                    .and_then(|index| index.parse().ok())
                {
                    self.ws.nav.board.cursor = index;
                    self.ws.nav.board.error = None;
                }
            }
            NavOverlay::AddRepo => {
                let field = if key.ends_with("addrepo.path") {
                    Some(AddRepoField::Path)
                } else if key.ends_with("addrepo.url") {
                    Some(AddRepoField::Url)
                } else if key.ends_with("addrepo.parent") {
                    Some(AddRepoField::Parent)
                } else if key.ends_with("addrepo.name") {
                    Some(AddRepoField::Name)
                } else {
                    None
                };
                if let Some(field) = field {
                    self.add_repo_focus(field);
                }
            }
            NavOverlay::QuickManage => {
                self.ws.nav.quick.focus = if key.ends_with("quick.label") {
                    QuickField::Label
                } else if key.ends_with("quick.command") {
                    QuickField::Command
                } else if key.ends_with("quick.enter") {
                    QuickField::Enter
                } else {
                    QuickField::List
                };
            }
            _ => {}
        }
    }

    /// Advance the workspace scans and jobs; true when something on screen changed.
    pub(crate) fn poll_nav(&mut self) -> bool {
        let mut changed = self.poll_create();
        changed |= self.poll_cleanup();
        changed |= self.poll_add_repo();
        changed |= self.poll_task_group();
        changed |= self.poll_setup_guide();
        changed |= self.poll_workspace_list();
        changed |= self.poll_ports();
        changed |= self.poll_blame();
        changed |= self.poll_prs();
        changed |= self.poll_agent_handoff();
        changed
    }

    /// A worker is running that only a poll notices finishing.
    pub(crate) fn nav_pending(&self) -> bool {
        self.workspace_list_pending()
            || self.create_pending()
            || self.cleanup_pending()
            || self.add_repo_pending()
            || self.task_group_pending()
            || self.ports_pending()
            || self.blame_pending()
            || self.prs_pending()
    }

    /// Open or close the status bar's usage popover.
    pub fn toggle_usage_panel(&mut self) {
        if self.ws.nav.overlay == NavOverlay::Usage {
            self.close_nav_overlay();
        } else {
            // The popover offers plan limits only while reading them is off.
            self.agent_history_ensure_loaded();
            self.ws.nav.overlay = NavOverlay::Usage;
        }
    }
}
