//! Per-tab and per-pane terminal state.

use super::*;

/// One terminal tab that is not currently active: its shell and per-session state.
#[derive(Default)]
pub(crate) struct TerminalTabState {
    pub(crate) session: Option<TerminalSession>,
    pub(super) grid: (u16, u16),
    pub(crate) title: Option<String>,
    pub(super) remote: Option<RemoteTerminal>,
    pub(super) cwd: cwd::TerminalCwd,
    pub(super) restored: Option<lumen_terminal::terminal_store::TerminalSnapshot>,
    pub(super) last_save: u64,
    pub(super) dirty: bool,
    /// Last time this inactive tab's PTY was polled (throttled to 1 s).
    pub(super) last_poll: Option<Instant>,
    /// The agent this tab runs, remembered for hibernation.
    pub(crate) agent: Option<crate::agent_hibernate::TabAgent>,
    /// The worktree whose run script this tab's process is.
    pub(crate) run_of: Option<String>,
}

/// What the terminal toolbar strip reads for one terminal tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalTabInfo {
    pub title: String,
    pub active: bool,
    pub exited: bool,
}

/// Active phone-fitted terminal geometry, held across desktop resizes until released/restored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MobileViewport {
    pub(super) cols: u16,
    pub(super) rows: u16,
    pub(super) restore_at: Option<Instant>,
}

/// The embedded terminal session and its snapshot bookkeeping.
pub(crate) struct TerminalState {
    /// Dock group this terminal state belongs to (`PRIMARY_GROUP` for the centre pane).
    pub(crate) group: u32,
    /// The shell being opened should join a detached daemon session when there is one.
    #[cfg_attr(not(unix), allow(dead_code, reason = "not used on this platform"))]
    pub(super) joining: bool,
    pub(crate) session: Option<TerminalSession>,
    /// Inactive terminal tabs (the active one lives in the fields below so the rest of the
    /// state keeps addressing `self.terms.term.session`), in strip order without the active slot.
    pub(crate) tabs: Vec<TerminalTabState>,
    /// Position of the active terminal tab among `tabs.len() + 1` tabs.
    pub(crate) tab_index: usize,
    /// Where the view drew the grid this frame (pointer mapping and PTY size).
    pub(crate) grid_report: Cell<Option<TerminalGrid>>,
    pub(crate) pointer: pointer::TerminalPointer,
    pub(crate) search: search::TerminalSearch,
    /// Command history picker (OSC 133 finished commands of this session).
    pub(crate) history: history::TerminalHistoryPicker,
    /// Inline title rename field.
    pub(crate) rename: rename::TerminalRename,
    /// Multi-line paste waiting for confirmation.
    pub(crate) paste_prompt: Option<paste::PendingPaste>,
    /// This pane is selected for broadcast input from other selected terminal panes.
    pub(crate) broadcast: bool,
    /// When the last bell rang, for the visual flash.
    pub(crate) bell_flash: Option<Instant>,
    /// Serial of the last bell, so the view restarts its rim flash on a repeated bell.
    pub(crate) bell_serial: u64,
    /// Directory of the shell (reported or looked up).
    pub(crate) cwd: cwd::TerminalCwd,
    /// Name the user gave the terminal tab (`/terminal rename`).
    pub(crate) title: Option<String>,
    /// The SSH host the active tab was started on, `None` for a local shell.
    pub(crate) remote: Option<RemoteTerminal>,
    /// The link under the pointer where the context menu opened.
    pub(crate) context_link: Option<String>,
    /// The link under the pointer (drawn underlined).
    pub(crate) hover: Option<TerminalLink>,
    /// Whether the last poll reported the terminal as focused (DECSET 1004).
    pub(crate) focus_reported: Option<bool>,
    /// Opens a clicked web link; tests swap in a recorder.
    pub(crate) link_opener: fn(&str) -> bool,
    /// IME composition shown at the cursor until it commits.
    pub(crate) preedit: String,
    pub(crate) close_armed: Option<Instant>,
    /// Scrollback of the last session, shown until a shell starts. Set from `tick` when the
    /// restore job finishes.
    pub(crate) restored: Option<lumen_terminal::terminal_store::TerminalSnapshot>,
    /// Restore running off the UI thread; its result is dropped when a shell starts first.
    pub(crate) restore_job: Option<Job<Option<lumen_terminal::terminal_store::TerminalSnapshot>>>,
    /// Snapshot write running off the UI thread; `dirty` clears when it reports success.
    pub(crate) snapshot_job: Option<Job<bool>>,
    /// What the restore job runs (replaced by tests with a gated worker).
    pub(crate) restorer:
        fn(&Path, &Path) -> Option<lumen_terminal::terminal_store::TerminalSnapshot>,
    pub(crate) last_save: u64,
    pub(crate) store_cache: Option<lumen_terminal::terminal_store::TerminalStore>,
    pub(crate) dirty: bool,
    pub(crate) grid: (u16, u16),
    /// Recent pasted images shown as chips above the terminal (max 4).
    pub(crate) recent_images: Vec<images::TerminalImageChip>,
    /// The agent the active tab runs, remembered for hibernation.
    pub(crate) agent: Option<crate::agent_hibernate::TabAgent>,
    /// The worktree whose run script the active tab's process is.
    pub(crate) run_of: Option<String>,
    pub(crate) mobile_viewport: Option<MobileViewport>,
    /// Desktop grid captured when the first mobile lease began (headless restore has no pane report).
    pub(crate) mobile_previous_grid: Option<(u16, u16)>,
    /// This pane's own font size in px (zoom keys); `None` follows the Settings size. Not saved.
    pub(crate) font_zoom: Option<f32>,
}

impl Default for TerminalState {
    fn default() -> Self {
        Self {
            joining: false,
            group: PRIMARY_GROUP,
            session: None,
            tabs: Vec::new(),
            tab_index: 0,
            grid_report: TerminalState::new_grid_report(),
            pointer: pointer::TerminalPointer::default(),
            search: search::TerminalSearch::default(),
            history: history::TerminalHistoryPicker::default(),
            rename: rename::TerminalRename::default(),
            paste_prompt: None,
            broadcast: false,
            bell_flash: None,
            bell_serial: 0,
            cwd: cwd::TerminalCwd::default(),
            title: None,
            remote: None,
            context_link: None,
            hover: None,
            focus_reported: None,
            link_opener: crate::os::open_in_browser,
            preedit: String::new(),
            close_armed: None,
            restored: None,
            restore_job: None,
            snapshot_job: None,
            restorer: restore_first_snapshot,
            last_save: 0,
            store_cache: None,
            dirty: false,
            grid: (0, 0),
            recent_images: Vec::new(),
            agent: None,
            run_of: None,
            mobile_viewport: None,
            mobile_previous_grid: None,
            font_zoom: None,
        }
    }
}

impl TerminalState {
    /// Stop every shell owned by this pane and drop its tabs.
    pub(crate) fn shutdown(&mut self) {
        if let Some(mut session) = self.session.take() {
            session.kill();
        }
        for tab in self.tabs.drain(..) {
            if let Some(mut session) = tab.session {
                session.kill();
            }
        }
        self.tab_index = 0;
        self.title = None;
        self.remote = None;
        self.cwd = Default::default();
        self.restored = None;
        self.restore_job = None;
        self.snapshot_job = None;
        self.dirty = false;
        self.broadcast = false;
        self.paste_prompt = None;
        self.history = Default::default();
        self.rename.reset();
        self.bell_flash = None;
        self.mobile_viewport = None;
        self.mobile_previous_grid = None;
    }

    /// A shell owns the screen (or the terminal closed): drop the restored scrollback and any
    /// restore still running.
    pub(crate) fn forget_restored(&mut self) {
        self.restored = None;
        self.restore_job = None;
    }

    /// Tabs in the strip, including the active one.
    pub(crate) fn tab_count(&self) -> usize {
        if self.session.is_some() || self.restored.is_some() || !self.tabs.is_empty() {
            self.tabs.len() + 1
        } else {
            0
        }
    }

    /// Index of the active tab within `0..tab_count()`.
    pub(crate) fn active_tab_index(&self) -> usize {
        self.tab_index.min(self.tab_count().saturating_sub(1))
    }

    /// Take over the tabs of `other`, keeping the tab shown here in front.
    pub(crate) fn absorb(&mut self, mut other: TerminalState) {
        if self.tab_count() == 0 {
            other.group = self.group;
            *self = other;
            return;
        }
        if other.session.is_some() || other.restored.is_some() {
            self.tabs.push(other.stash_active());
        }
        self.tabs.append(&mut other.tabs);
    }

    /// Move the active session into a stashed tab.
    pub(crate) fn stash_active(&mut self) -> TerminalTabState {
        TerminalTabState {
            session: self.session.take(),
            grid: self.grid,
            title: self.title.take(),
            remote: self.remote.take(),
            cwd: std::mem::take(&mut self.cwd),
            restored: self.restored.take(),
            last_save: self.last_save,
            dirty: self.dirty,
            last_poll: None,
            agent: self.agent.take(),
            run_of: self.run_of.take(),
        }
    }

    /// Make `tab` the active session.
    /// The terminal of agent run `id`, in whichever tab of this pane holds it.
    pub(crate) fn agent_session_mut(&mut self, id: u64) -> Option<&mut TerminalSession> {
        if self.agent.as_ref().is_some_and(|agent| agent.id == id) {
            return self.session.as_mut();
        }
        self.tabs
            .iter_mut()
            .find(|tab| tab.agent.as_ref().is_some_and(|agent| agent.id == id))
            .and_then(|tab| tab.session.as_mut())
    }

    /// Put the active tab at the end of the strip and show the stashed tab `index` again.
    pub(crate) fn show_stashed_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        let target = self.tabs.remove(index);
        let added = self.stash_active();
        self.tabs.push(added);
        self.load_tab(target);
        self.tab_index = index;
    }

    pub(crate) fn load_tab(&mut self, tab: TerminalTabState) {
        self.session = tab.session;
        self.grid = tab.grid;
        self.title = tab.title;
        self.remote = tab.remote;
        self.cwd = tab.cwd;
        self.restored = tab.restored;
        self.last_save = tab.last_save;
        self.dirty = tab.dirty;
        self.agent = tab.agent;
        self.run_of = tab.run_of;
    }
}

/// Title shown on a terminal tab: the custom name, else the program's OSC title, else Terminal N.
pub(super) fn tab_title(
    custom: Option<String>,
    shell: Option<String>,
    index: usize,
    total: usize,
) -> String {
    custom.or(shell).unwrap_or_else(|| {
        if total > 1 {
            format!("Terminal {}", index + 1)
        } else {
            "Terminal".to_owned()
        }
    })
}
