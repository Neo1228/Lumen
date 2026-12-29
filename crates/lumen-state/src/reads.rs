//! Read-only accessors for the app's view and the headless CLI.
//!
//! `State`'s fields are private. Everything the view paints, and everything `lumen-cli`
//! prints, comes through the views below or through the intent methods next to the code
//! they drive. A view is a small `Copy` struct of borrows (`&T`, `&str`) and scalars built
//! on demand from the fields of one concern, so it copies nothing and allocates nothing:
//! after inlining it is the field read it replaces. Views are read-only; a change goes
//! through an intent method.

use lumen_core::dock::{DockDropZone, PRIMARY_GROUP};
use lumen_core::tabs::TabKind;
use lumen_core::workbench::Workbench;

use lumen_editor::diagnostics::Diagnostic;
use lumen_editor::editor::EditorState;
use lumen_editor::editor_tools::LspDiagnostic;
use lumen_integrations::keepawake::KeepAwakeMode;
use lumen_provider::{Effort, HarnessMode};
use lumen_workspace::automations::AutomationStore;
use lumen_workspace::plugins::Plugin;
use lumen_workspace::projects::ProjectStore;

use crate::State;
use crate::agents::AgentRun;
use crate::approvals::ApprovalMode;
use crate::drag::TabDrag;
use crate::model::Session;
use crate::palette_sources::JumpFilter;
use crate::types::{
    CenterTab, ContextMenuState, DragKind, InboxEntry, JumpEntry, PickerKind, ViewerState,
};

/// Pointer-drag previews the dock and the tab strips paint: which tab is held and over what.
#[derive(Clone, Copy, Debug)]
pub struct TabDragView<'a> {
    /// The tab being dragged, and the group it started in.
    pub dragging: Option<&'a TabKind>,
    pub drag_group: u32,
    /// The tab it would be dropped before, and that tab's group.
    pub drop_target: Option<&'a TabKind>,
    pub drop_group: u32,
    /// The pane or pane edge the drop would land on.
    pub zone: Option<DockDropZone>,
}

/// The composer's text state: the draft, its caret and the IME preedit.
#[derive(Clone, Copy, Debug)]
pub struct ComposerView<'a> {
    pub draft: &'a str,
    pub cursor: usize,
    pub preedit: &'a str,
}

/// The picker overlay: which list is open, the highlighted row, the query and the result lists.
#[derive(Clone, Copy, Debug)]
pub struct PickerView<'a> {
    pub kind: PickerKind,
    pub index: usize,
    pub query: &'a str,
    /// Composing IME text spliced after the query.
    pub preedit: &'a str,
    pub quick_results: &'a [String],
    pub jump_results: &'a [JumpEntry],
    pub jump_filter: JumpFilter,
    /// The Filter menu of the Jump palette is open.
    pub jump_filter_open: bool,
}

/// Settings the settings page and the composer show.
#[derive(Clone, Copy, Debug)]
pub struct SettingsView<'a> {
    pub theme_dark: bool,
    pub vim_mode: bool,
    pub format_on_save: bool,
    pub remote_schemas: bool,
    pub approval_mode: ApprovalMode,
    pub notifications: bool,
    pub keepawake_mode: KeepAwakeMode,
    pub sample_data: bool,
    pub provider: &'a str,
    pub model: &'a str,
    pub effort: Effort,
    pub mode: HarnessMode,
    pub pet_enabled: bool,
}

/// Scroll offsets: chat rows scrolled up from the bottom, list rows, and pixels.
#[derive(Clone, Copy, Debug)]
pub struct ScrollView {
    pub scroll_up: f32,
    pub files_scroll: usize,
    pub inbox_scroll: usize,
    pub settings_scroll: f32,
    pub viewer_scroll: f32,
    pub sidebar_scroll: usize,
    pub worker_sheet_scroll: f32,
}

/// Which panes are open, the center tab and the window size.
#[derive(Clone, Copy, Debug)]
pub struct PanelsView {
    pub center_tab: CenterTab,
    pub sidebar_open: bool,
    pub sidebar_width: f32,
    pub inspector_open: bool,
    pub inspector_wide: bool,
    pub split_terminal: bool,
    pub worker_sheet: Option<u32>,
    pub viewport: (f32, f32),
}

/// Pointer-driven state: position, hover, drags, the context menu and the session search.
#[derive(Clone, Copy, Debug)]
pub struct InputView<'a> {
    pub pointer: (f32, f32),
    pub hovered: Option<&'a str>,
    pub drag: Option<DragKind>,
    pub drag_split: Option<u32>,
    pub context_menu: Option<&'a ContextMenuState>,
    /// Keyboard-highlighted row of a session/file menu (`context_menu_entries`); `None` until an
    /// arrow key is pressed.
    pub context_menu_index: Option<usize>,
    /// Active row of every open menu level (root first), for submenu highlights.
    pub context_menu_cursor: lumen_keymap::menu_nav::MenuCursor<'a>,
    pub searching: bool,
    pub search: &'a str,
    /// Composing IME text for the sidebar search field.
    pub search_preedit: &'a str,
}

/// The inspector: the open file or diff, the editor on it and the diagnostics beside it.
#[derive(Clone, Copy, Debug)]
pub struct InspectorView<'a> {
    pub viewer: Option<&'a ViewerState>,
    pub viewer_preview: bool,
    pub viewer_split_preview: bool,
    pub edit_mode: bool,
    pub editor: Option<&'a EditorState>,
    pub lsp_diagnostics: &'a [LspDiagnostic],
    pub diagnostics: &'a [Diagnostic],
    pub terminal_error: Option<&'a str>,
}

/// Plugins, automations and projects the settings page lists.
#[derive(Clone, Copy, Debug)]
pub struct ExtensionsView<'a> {
    pub plugins: &'a [Plugin],
    pub automations: &'a AutomationStore,
    pub projects: &'a ProjectStore,
}

impl State {
    // Conversation and headless summary.

    pub fn sessions(&self) -> &[Session] {
        &self.chats.sessions
    }

    pub fn busy(&self) -> bool {
        self.chat.turn.busy()
    }

    /// Whether a prompt sent now to the chat on screen would start a turn.
    pub fn ready_for_turn(&self) -> bool {
        !self.enter_would_queue()
    }

    pub fn status(&self) -> &str {
        &self.status
    }

    pub fn total_tokens(&self) -> u64 {
        self.chats.total_tokens
    }

    pub fn total_cost(&self) -> f64 {
        self.chats.total_cost
    }

    pub fn cwd(&self) -> &std::path::Path {
        &self.ws.cwd
    }

    pub fn agents(&self) -> &[AgentRun] {
        &self.fleet.agents
    }

    pub fn selected_agent(&self) -> Option<u32> {
        self.fleet.selected_agent
    }

    pub fn streaming(&self) -> Option<(usize, usize)> {
        self.turn_slot(&self.active_session_id()).or_else(|| {
            self.chat
                .turn
                .running()
                .find_map(|(id, _)| self.turn_slot(id))
        })
    }

    pub fn inbox(&self) -> &[InboxEntry] {
        &self.attention.inbox
    }

    /// True when the message group keyed `key` shows its full detail.
    pub fn is_detail_expanded(&self, key: &str) -> bool {
        self.transcript.expanded_details.contains(key)
    }

    pub fn workbench(&self) -> &Workbench {
        &self.layout.bench
    }

    // Views.

    pub fn composer(&self) -> ComposerView<'_> {
        ComposerView {
            draft: &self.composer.draft,
            cursor: self.composer.cursor,
            preedit: &self.composer.preedit,
        }
    }

    pub fn picker(&self) -> PickerView<'_> {
        PickerView {
            kind: self.palette.picker,
            index: self.palette.picker_index,
            query: &self.palette.picker_query,
            preedit: self.composer.fields.picker.preedit(),
            quick_results: &self.palette.quick_results,
            jump_results: &self.palette.jump_results,
            jump_filter: self.palette.jump_filter,
            jump_filter_open: self.palette.jump_filter_open,
        }
    }

    pub fn tab_drag(&self) -> TabDragView<'_> {
        let drag = self.layout.drag.tab();
        TabDragView {
            dragging: drag.map(TabDrag::tab),
            drag_group: drag.map_or(PRIMARY_GROUP, TabDrag::group),
            drop_target: drag.and_then(TabDrag::over).map(|(_, tab)| tab),
            drop_group: drag.map_or(PRIMARY_GROUP, TabDrag::over_group),
            zone: drag.and_then(TabDrag::zone),
        }
    }

    pub fn settings(&self) -> SettingsView<'_> {
        SettingsView {
            theme_dark: self.app.theme_dark,
            vim_mode: self.code.vim_mode,
            format_on_save: self.code.format_on_save,
            remote_schemas: self.code.remote_schemas,
            approval_mode: self.chat.approval_mode,
            notifications: self.attention.notifications,
            keepawake_mode: self.attention.keepawake_mode,
            sample_data: self.host.sample_data,
            provider: &self.models.provider,
            model: &self.models.model,
            effort: self.models.effort,
            mode: self.models.mode,
            pet_enabled: self.pet_enabled(),
        }
    }

    pub fn scroll(&self) -> ScrollView {
        ScrollView {
            scroll_up: self.transcript.scroll_up,
            files_scroll: self.layout.files_scroll,
            inbox_scroll: self.layout.inbox_scroll,
            settings_scroll: self.layout.settings_scroll,
            viewer_scroll: self.preview.viewer_scroll,
            sidebar_scroll: self.layout.sidebar_scroll,
            worker_sheet_scroll: self.fleet.worker_sheet_scroll,
        }
    }

    pub fn panels(&self) -> PanelsView {
        PanelsView {
            center_tab: self.center_tab(),
            sidebar_open: self.layout.sidebar_open,
            sidebar_width: self.layout.sidebar_width,
            inspector_open: self.layout.inspector_open,
            inspector_wide: self.layout.inspector_wide,
            split_terminal: self.dock().is_split(),
            worker_sheet: self.fleet.worker_sheet,
            viewport: self.layout.viewport,
        }
    }

    pub fn input(&self) -> InputView<'_> {
        InputView {
            pointer: self.frame.pointer,
            hovered: self.frame.hovered.as_deref(),
            drag: self.layout.drag.kind(),
            drag_split: self.layout.drag.seam(),
            context_menu: self.frame.context_menu.as_ref(),
            context_menu_index: self.frame.menu.levels.root_active(),
            context_menu_cursor: self.frame.menu.levels.cursor(),
            searching: self.chats.searching,
            search: &self.chats.search,
            search_preedit: &self.chats.search_preedit,
        }
    }

    pub fn inspector(&self) -> InspectorView<'_> {
        InspectorView {
            viewer: self.preview.viewer.as_ref(),
            viewer_preview: self.preview.viewer_preview,
            viewer_split_preview: self.preview.viewer_split_preview,
            edit_mode: self.code.edit_mode,
            editor: self.code.editor.as_ref(),
            lsp_diagnostics: &self.code.lsp_diagnostics,
            diagnostics: &self.code.diagnostics,
            terminal_error: self.terms.terminal_error.as_deref(),
        }
    }

    pub fn extensions(&self) -> ExtensionsView<'_> {
        ExtensionsView {
            plugins: &self.ext.plugins,
            automations: &self.automation.automations,
            projects: &self.ws.projects,
        }
    }
}
