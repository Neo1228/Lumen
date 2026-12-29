//! Lumen application state: sessions, persistence, slash commands, provider requests, background event polling, and keyboard/scroll input.
//!
//! See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unreachable_pub)]
#![warn(unused_qualifications, rust_2018_idioms)]
#![warn(clippy::print_stdout)]
#![warn(missing_debug_implementations)]
#![warn(
    clippy::too_many_lines,
    clippy::map_err_ignore,
    clippy::clone_on_ref_ptr,
    clippy::allow_attributes_without_reason
)]

pub mod a11y_i18n_parts;
mod accounts;
mod admin;
mod agent_backend;
mod agent_change;
mod agent_detach;
mod agent_handoff;
mod agent_hibernate;
mod agent_history;
mod agent_keys;
mod agent_launch;
mod agent_launch_detect;
mod agent_launch_plan;
mod agent_launch_sessions;
mod agent_maintain;
mod agent_registry;
mod agent_scenes;
mod agent_session_list;
pub use agent_session_list::{AGENT_SESSION_PAD_Y, AGENT_SESSION_ROW_H};
pub mod agent_status;
mod agent_surface;
mod agents;
mod app_menu;
mod app_menu_native;
pub mod approval_reading;
mod approval_reply;
pub mod approval_risk;
mod approval_rules;
mod approvals;
mod artifacts;
mod attach_picker;
mod attachments;
mod attention;
pub mod attention_list;
mod authorship;
mod automation;
mod automations_ui;
mod bots_host;
mod bots_ui;
mod browser;
mod chat;
pub mod chat_agents_parts;
mod chat_compact;
mod chat_context;
mod chat_extras;
mod chat_mention;
mod chat_options;
mod chat_purge;
mod chat_queue;
mod chat_shake;
mod checkpoints;
mod cli_accounts;
mod clipboard;
mod clipboard_image;
mod clock;
mod command_sandbox;
pub use lumen_common::sandbox::Level as CommandSandboxLevel;
mod common;
mod composer_field;
mod connections;
mod content_pins;
mod context_info;
mod crash;
mod dap;
mod dashboard;
mod deep_links;
mod dictation;
mod dock;
mod draft;
mod drag;
mod model_catalog;
mod os_ui;
mod user_input_cards;
pub use drag::WorkspaceDropZone;
mod continue_in;
mod editor;
pub mod editor_files_parts;
mod emulator_screen;
mod error_text;
mod errors;
mod evidence;
mod extents;
mod file_jobs;
mod file_trash;
mod files;
pub mod fixup_parts;
mod forge;
mod forge_pages;
mod git;
pub mod git_parts;
mod goal_check;
mod history;
mod history_cli;
mod hooks_trust;
mod host;
pub mod i18n;
mod image_lightbox;
mod inbox;
mod input;
mod kanban;
mod keymap;
mod layout;
mod lsp;
mod mcp_extras;
mod menu_nav;
mod menus;
mod model;
mod model_routing;
pub mod motion_parts;
mod notes;
mod notify;
mod onboarding;
mod orchestration;
mod os;
pub mod overlay_dialogs;
mod owner_state;
mod pages;
mod palette;
mod palette_sources;
mod pane_prefs;
mod panes;
mod perf_notices;
mod persist;
mod pet;
#[cfg(test)]
mod picker_tests;
pub mod pixel_parts;
pub mod platform_cli_parts;
mod plugin_actions;
mod plugin_catalog;
mod plugin_host;
mod plugin_language;
mod plugin_scenes;
mod plugins;
mod projects;
mod provider_headers;
mod reads;
mod remote_hosts;
mod remote_prompt;
mod report;
mod restore_guard;
mod sample;
mod scenes;
mod scenes_chat;
mod scenes_forge;
mod scenes_viewers;
mod selection;
mod session;
mod session_nav;
mod session_undo;
mod settings;
pub mod settings_a_parts;
pub mod settings_b_parts;
mod sharing;
pub mod sidebar_home_parts;
mod sidebar_plan;
mod skill_draft;
mod skill_review;
mod skills;
mod slash;
mod slash_popup;
mod spend_limit;
pub use spend_limit::SPEND_LIMIT_CHOICES;
mod stats;
mod status;
mod status_bar;
mod subagents;
pub mod terminal_browser_parts;
mod usage_limit;
pub use status::{StatusKind, StatusMessage};
mod tabs;
pub use tabs::{BROWSER_TAB, DIFF_TAB, EDITOR_TAB_PREFIX};
mod platform;
mod pr_notice;
mod tasks;
mod terminal;
mod tick;
mod todos;
mod turn_machine;
mod turn_state;
#[cfg(test)]
mod two_windows;
mod types;
mod updates;
mod util;
pub mod view_jobs;
mod viewer_ext;
pub mod window_registry;
mod workspace;
mod workspace_info;
mod workspace_search;
mod workspaces;

#[cfg(any(test, feature = "test-support"))]
mod test_hooks;
#[cfg(any(test, feature = "test-support"))]
pub use self::test_hooks::RawFields;
#[cfg(test)]
mod tests;

/// The declarative plugin UI tree and JSON values, for the views that draw plugin panels.
pub mod plugin_ui {
    pub use lumen_workspace::plugins::v2::ui_tree::*;
    pub use serde_json::{Value, json};
}
pub use self::accounts::{
    AccountModel, AccountProfile, AccountRow, LimitNote, PROFILE_PROVIDERS, profile_provider_for,
};
pub use self::agent_change::AgentChange;
pub use self::agent_launch::{
    AGENT_CATALOG_FILE, AgentCli, AgentFailure, AgentField, QUICK_FAILURE_WINDOW,
};
pub use self::agent_launch_detect::{AGENT_CLIS, AgentCliSpec, AgentCliStatus, agent_spec};
pub use self::agent_launch_sessions::{AgentSessionEntry, discover_agent_sessions};
pub use self::agent_maintain::AgentCommandPrompt;
pub use self::agent_registry::{RegistryRow, RegistryStatus};
pub use self::agent_status::{
    AGENT_AUTH_BLOCK_QUIET_MS, AGENT_DONE_QUIET_MS, AgentOutcome, AgentStatusRow, AgentStatusState,
    ConfigStyle, DotState, HOOK_SILENCE_BEFORE_PROGRAM_STATUS_FALLBACK_MS, HookUpdate,
    InstallState, InstallStatus, InstallerSpec, MANAGED_AGENTS, ProgramStatusFacet, StatusOrigin,
    StatusPayload, StatusTransition, SubagentRow,
};
pub use self::agent_surface::{AgentSurface, chat_provider_for};
pub use self::agents::AgentRole;
pub use self::agents::AgentRun;
pub use self::agents::RunState;
pub use self::app_menu::{AppMenuAction, AppMenuId, AppMenuItem, AppMenuState};
pub use self::approval_reply::{APPROVAL_REPLY_KEY, QUESTION_TYPED_PREFIX};
pub use self::approvals::ApprovalMode;
pub use self::artifacts::{ARTIFACTS_SHOWN, Artifact, ArtifactActionFilter, ArtifactPreview};
pub use self::attachments::COMPOSER_CHIPS_H;
pub use self::bots_ui::{AgentChoice, BotChatRow, BotPage, BotPrefs, BotRow, TemplatesUi};
pub use self::goal_check::GoalStatus;
pub use self::plugin_catalog::{
    Gallery as PluginGallery, GalleryAction, GalleryRow, GallerySource,
};
pub use self::plugin_host::{
    DetailCapability, DetailSetting, DetailSettingKind, DockPanel as PluginDockPanel, PluginDetail,
    PluginStatusItem, Surface as PluginSurface, SurfaceView as PluginSurfaceView,
    UreqNet as PluginNet,
};
pub use self::sidebar_plan::{
    BOT_CHAT_H, BOT_GAP, BOT_ROW_H, BOTS_HEAD_H, BOTS_RULE_H, TASK_SIDEBAR_ROW_H,
};
pub use self::user_input_cards::{MIN_SECRET_CHARS, secret_field_key};
pub use lumen_agents::maintain::CommandKind as AgentCommandKind;
pub use lumen_orchestration::model::{
    AgentConfig as OrchestrationAgentConfig, AgentRole as OrchestrationRole,
    Decider as OrchestrationDecider, GateSpec as OrchestrationGate,
    PermissionRequest as OrchestrationPermission,
    PermissionStatus as OrchestrationPermissionStatus, Run as OrchestrationRun,
    RunState as OrchestrationRunState, Task as OrchestrationTask,
    TaskState as OrchestrationTaskState,
};

/// Make every MCP connection of this process send the stored sign-in of its server, for a
/// headless process that serves MCP without opening a `State` (`lumen mcp proxy`).
pub fn install_mcp_token_source(data_dir: PathBuf) {
    settings::install_token_source(data_dir);
}

/// The bot model and its parts, for the view.
pub mod bots {
    pub use lumen_bots::connector::ConnectorStatus;
    pub use lumen_bots::items::{Item, ItemComment, ItemStatus, day_text};
    pub use lumen_bots::memory::{Fact, HistoryEntry};
    pub use lumen_bots::model::{
        Bot, BotMode, BotSchedule, BotScope, ConnectorKind, LookAround, PrWatch, WebhookConfig,
        WebhookProvider,
    };
    pub use lumen_bots::rooms::GroupRoom;
    pub use lumen_bots::templates::{Category, TEMPLATES, Template};
    pub use lumen_bots::{AccessRequest, BotEvent, EventKind};
}
pub use self::authorship::{AuthorFilter, LineAuthor};
pub use self::automations_ui::{
    AUTOMATION_ZONES, AutomationField, AutomationPreset, AutomationRunRow, AutomationTab,
};
pub use self::browser::{
    BrowserBookmark, BrowserClearKind, BrowserLogTab, BrowserMenuAction, BrowserOverlay, BrowserUi,
    FrozenTab, LinkAsk, PickMode,
};
pub use self::browser::{BrowserChrome, DESIGN_NOTE_KEY, DesignPick};
pub use self::browser::{
    download_text as browser_download_text, status_text as browser_status_text,
};
pub use self::chat_extras::{COPY_FEEDBACK_TTL, ChatFindBarView, ChatFindMatch, mention_spans};
pub use self::chat_mention::{MENTION_ROWS, MentionRow, mention_token_at};
pub use self::chat_queue::QueuedCard;
pub use self::checkpoints::{
    CheckpointTurn, FileAction, PendingFileRewind, RewindPath, TurnChange,
};
pub use self::cli_accounts::{CliAccountRow, CliKind, LoginCommand};
pub use self::clipboard::Clipboard;
pub use self::composer_field::field::{
    FieldBox, FieldDisplay, field_display, index_at_x, line_scroll,
};
pub use self::composer_field::{
    COMPOSER_FONT_PX, COMPOSER_FOOTER_CHIP_H, COMPOSER_FOOTER_H, COMPOSER_FOOTER_MT,
    COMPOSER_LINE_H, ComposerGeometry, ComposerPaint, FIELD_PAD_Y, TEXT_INSET_X, USAGE_BANNER_H,
    chat_lane_width, composer_measure,
};
pub use self::context_info::{
    ContextPanelRow, ContextSummary, ContextUsage, MemoryFileInfo, format_context_tokens,
};
pub use self::crash::{CrashReport, install_panic_hook};
pub use self::dashboard::{
    CardApproval, DASHBOARD_AGENT_ROWS_SHOWN, DashboardAgentRow, DashboardCard, DashboardLane,
};
pub use self::dictation::{
    DictationBackends, DictationEngine, DictationLanguage, DictationPhase, Recorder, RecorderKind,
};
pub use self::editor::CellEditView;
pub use self::editor::{
    BarAction, BarField, BarKind, BarView, BpMark, BpRow, BpSpec, COMPLETION_ROWS, Category,
    CompletionRow, CompletionView, ConsoleLine, DebugView, EDITOR_BAR_ERROR_H, EDITOR_BAR_H,
    EDITOR_FOOTER_H, EditPrompt, EditorBar, EditorDecor, EditorFooter, EditorMarks,
    EditorStatusPicker, EditorTabInfo, Frame, FunctionBp, HoverPopup, InlayHintSpan, LineSpan,
    LspMenuRow, LspMenuView, MENU_ROWS, MdBlock, MdLine, MdLineKind, MdSpan, MdStyle,
    PROBLEM_ROW_H, PROBLEM_ROWS, PendingAction, Phase, ProblemRow, PromptChoice, Section,
    SemanticClass, SemanticSpan, SignaturePopup, SplitView, Squiggle, SymbolPicker, SymbolRow,
    ThreadRow, VarRow, WatchRow, layout_markdown,
};
pub use self::extents::ScrollRegion;
pub use self::files::{FileInlineView, FileTreeEntry, GitMark, InlineMode, OpenInApp, SelectMode};
pub use self::forge_pages::{
    AutoMerge, CheckLog, ChecksPanel, MergeButton, MergeDecision, MergeTone, PrDiff, PrDraft,
    PrDraftTarget, PrEditField, PrEditScope, PrEditor, PrFileView, PrFilesState, PrLifecycle,
    PrLoad, PrPage, PrTab, ProjectCellEdit, ProjectInputFocus, ProjectsPage, QueryState, ReactSpot,
    ReviewKind, TaskKindFilter, TaskQuery, TaskRepo, TaskSourceFilter, TaskStateFilter, TasksPage,
    merge_decision, parse_task_query, review_kind,
};
pub use self::git::{
    BottomPiece, BranchEdit, BranchInfo, CommitDetail, CommitRef, CommitRow, DepthConfirm,
    FailureKind, GraphRow, HistoryLoad, LANE_COLORS, OperationKind, OperationStep, PrDialog,
    PrField, Recovery, RecoveryAction, RefKind, ScmDepth, ScmView, StashEntry, TopPiece,
};
pub use self::git::{
    BranchCompare, CONFLICT_HEAD_H, CONFLICT_LINE_H, ChangeScope, CompareText, ConflictBlock,
    ConflictChoice, ConflictLoad, ConflictRow, ConflictView, DRAFT_H, DiffFile, DiffLayout,
    DiffLine, DiffLoad, DiffRow, DiffSource, DiffView, DraftAnchor, FOLD_H, HUNK_H, ImageDiff,
    InspectorTab, LINE_H, LineKind, NOTE_H, NoteSide, NoticeKind, PrimaryKind, QUOTE_LINE_H, ROW_H,
    ReviewNote, ReviewNotes, SECTION_H, ScmAction, ScmArea, ScmBusy, ScmConfirm, ScmEntry,
    ScmField, ScmKind, ScmLoad, ScmMenu, ScmMenuItem, ScmNotice, ScmPrimary, ScmRow, ScmSnapshot,
    ScmState, ScopeFiles,
};
pub use self::history::{HistoryRange, HistoryRow};
pub use self::history_cli::CliSessionRow;
pub use self::i18n::Language;
pub use self::image_lightbox::LightboxView;
pub use self::kanban::{Board, CardDragView};
pub use self::keymap::{
    ACTIONS as KEYMAP_ACTIONS, Category as ShortcutCategory, KEYBINDINGS_FILE, Keymap,
    Scope as ShortcutScope, ShortcutConflict, ShortcutGroup, ShortcutRow, ZOOM_MAX, ZOOM_MIN,
};
pub use self::menu_nav::MenuCursor;
pub use self::menus::{
    EditorMenuAction, MenuAction, MenuEntry, Pick, RowOp, RowTarget, ScmCommitOp, ScmRowOp,
};
pub use self::model::Msg;
pub use self::model::RoleKind;
pub use self::model::Session;
pub use self::model::ToolNote;
pub use self::notes::NoteEntry;
pub use self::notify::{
    DeliveryBlock, DeliveryDecision, InboxFilter, NotificationStatus, QUIET_HOURS_DEFAULT_END,
    QUIET_HOURS_DEFAULT_START, Toast, ToastKind, format_minutes_of_day, format_quiet_window,
    minutes_in_quiet_window, parse_minutes_of_day,
};
pub use self::onboarding::{OnboardingState, OnboardingStep, ProviderCheck};
pub use self::panes::PeekView;
pub use connections::{Connection, ConnectionStatus, ProviderFix};
pub use editor::{Carry, Syntax, indent_guides, indent_unit};
/// Lower-crate error or reason text in the UI language, for a field a view shows directly.
/// The stored text stays English.
#[must_use]
pub fn localized_error(raw: &str) -> String {
    error_text::localize(raw)
}
pub use self::emulator_screen::{EmulatorScreen, ScreenFrame};
pub use self::evidence::{CheckKind, Claim, EvidenceItem, EvidenceRecord, Verdict};
pub use self::model_routing::RoutedWork;
pub use self::orchestration::{
    ORCHESTRATION_AGENTS, ORCHESTRATION_STARTERS, OrchestrationNumber, OrchestrationStarter,
    orchestration_agent_for, orchestration_next_agent,
};
pub use self::os::shift_prefix;
pub use self::os_ui::{
    DesktopOs, localize_keys, machine_name_hint_id, privacy_card_ids, settings_page,
    sound_volume_supported, unread_badge_id,
};
pub use self::overlay_dialogs::{
    ConfirmFocus, ConfirmKind, ConfirmState, ExportDialog, LargePaste, NotificationCard,
    OverlayDialogs, ShortcutsSheet, TrustChange, TrustGate, TrustItem, TrustKind, TrustState,
    UpdateDialog, WORKSPACE_COLORS, WorkspaceDetails,
};
pub use self::pages::PageKind;
pub use self::palette::PaletteCommand;
pub use self::palette_sources::JumpFilter;
pub use self::pane_prefs::{
    AgentPermission, BRANCH_TEMPLATES, PanePrefs, supports_permission, valid_branch_template,
};
pub use self::persist::SaveStatus;
pub use self::pet::PetMood;
pub use self::platform::{CrashDialog, PILL_ROW_H, TelemetryPane, UpdatePill, UpdateStage};
pub use self::reads::{
    ComposerView, ExtensionsView, InputView, InspectorView, PanelsView, PickerView, ScrollView,
    SettingsView, TabDragView,
};
pub use self::remote_hosts::{
    AskpassPrompt, HostKey, RemoteChange, RemoteChat, RemoteEntry, RemoteFound, RemoteHostPorts,
    RemoteHostsUi, RemoteLink, RemoteModel, RemotePanel, RemotePort, RemoteRepo, RemoteSession,
    RemoteSetup, RemoteSidebarRow, RemoteStatus, RemoteTab, RemoteWorkspace, RemoteWorktree,
    TurnEnd, TurnHooks, askpass_helper, install_script,
};
pub use self::scenes::{SCENE_OWNERS, SceneBuilder, base_scene_count, owner_scenes, scenes};
pub use self::selection::{SelectableLine, TextPos};
pub use self::settings::{
    ARTIFACT_LIMIT_CHOICES, ARTIFACT_PREVIEW_CHOICES, DEFAULT_REMOTE_PORT, FETCH_MINUTES_CHOICES,
    FeatureFlag, MAX_REMOTE_HOSTS, RemoteHost, SearchEngine, WorkflowPrefs, valid_host,
};
pub use self::settings::{
    AUTO_SAVE_DELAY_DEFAULT, AUTO_SAVE_DELAY_MAX, AUTO_SAVE_DELAY_MIN, AUTO_SAVE_DELAY_STEP,
    Confirm, Density, DiffDefaultView, DoctorState, EDITOR_FONT_DEFAULT, EDITOR_FONT_MAX,
    EDITOR_FONT_MIN, EDITOR_LINE_HEIGHT_MAX, EDITOR_LINE_HEIGHT_MIN, EDITOR_WEIGHT_DEFAULT,
    EDITOR_WEIGHT_MAX, EDITOR_WEIGHT_MIN, EditorEndOfLine, EditorLigatures, GitFacts, Lang,
    LoadedTheme, MCP_CATALOG, MarkdownDefaultView, McpAuth, McpCatalogEntry, McpEntry, McpForm,
    McpNote, McpTransport, McpUi, MobileUi, NotifyEvent, NotifySound, Prefs, PrivacySecrets,
    PrivacyUi, ReduceMotion, RepoEnvRow, SEARCH_RESULT_LIMIT, SETTINGS_ALIASES, SETTINGS_ENTRIES,
    SettingsEntry, SettingsField, SettingsGroup, SettingsHit, SettingsMatch, SettingsPane,
    SettingsUi, TERMINAL_FONT_DEFAULT, TERMINAL_FONT_MAX, TERMINAL_FONT_MIN,
    TERMINAL_LINE_HEIGHT_DEFAULT, TERMINAL_LINE_HEIGHT_MAX, TERMINAL_LINE_HEIGHT_MIN,
    TERMINAL_SCROLLBACK_CHOICES, TerminalFontFamily, TerminalScheme, TerminalSchemeColors,
    ThemeFile, ToolProbe, WorkspaceMcpTrust, parse_alacritty_toml, parse_alacritty_yaml,
    parse_ghostty_conf, parse_hex_rgba, parse_itermcolors, parse_kitty_conf, parse_terminal_scheme,
    quote_word, search_settings, settings_row_shown, split_words, tailnet_diagnosis_text,
};
pub use self::settings::{
    AUTO_SAVE_PAUSE, HiddenWorktree, MenuBarMode, SettingsSub, TabOrder, TabSwitcherItem,
    TabSwitcherView,
};
pub use self::settings::{
    AccountRow as IntegrationAccountRow, Chip as IntegrationChip, DeviceUi, IntegrationsUi,
    ProviderState,
};
pub use self::sharing::{SHARE_DESTINATION_LABELS, SHARE_LINKS_LISTED};
pub use self::sidebar_plan::SidebarPlan;
pub use self::skill_review::{ReviewLine, ReviewLineKind, SkillReview};
pub use self::skills::{
    ContentReview, InstalledSkill, LoadMode, SkillEntry, SkillFilter, SkillFreshness, SkillKind,
    SkillScope, SkillTab,
};
pub use self::slash_popup::{SlashSuggestion, SlashSuggestionKind};
pub use self::stats::{DayStat, ModelStat, SessionStat, StatsRange, StatsSnapshot, UsageEntry};
pub use self::terminal::{
    FloatingBounds, GridRect, HistoryPickerView, PastePromptView, RenameView, SearchBarView,
    TerminalAction, TerminalGrid, TerminalTabInfo, TerminalView,
};
pub use self::types::CenterTab;
pub use self::types::DragKind;
pub use self::types::InboxEntry;
pub use self::types::LayoutWidths;
pub use self::types::WorkspaceMeta;
pub use self::types::{JumpEntry, JumpKind, JumpMeta, JumpStatus, PickerKind};
pub use self::updates::{UpdateSettings, UpdateStatus};
pub use self::usage_limit::{UsageLimitKind, UsageLimitPhase, UsageLimitView};
pub use self::viewer_ext::{
    MediaSnapshot, MermaidBlockView, PdfSnapshot, PdfZoom, notebook_image_bytes,
};
pub use self::workspace_info::is_detached_head;
pub use self::workspace_search::{
    ActiveMatch, ReplaceCheckpoint, ReplacedFile, SearchField, SearchPhase, SearchRow,
};
pub use self::workspaces::{
    ADD_REPO_ACTIONS, AddRepoField, AddRepoStep, AddRepoView, AgentMark, AgentMarkState,
    AlsoProject, BOARD_VISIBLE_ROWS, BoardRowView, BoardView, CLEANUP_IDLE_DAYS, CLEANUP_ROWS,
    CleanupFilter, CleanupOutcome, CleanupPhase, CleanupResult, CleanupRowView, CleanupView,
    CreateField, EvidenceTag, EvidenceTone, FieldView, GroupBy, HiddenKind, LinkKind, LinkRefKind,
    LinkTab, LinkedItem, MAX_QUICK_COMMANDS, NavOverlay, NewTabAction, NewTabRow, NewTabRowKind,
    NewTabSubRow, NewWorkspaceView, PortView, QuickAction, QuickCommand, QuickField,
    QuickManageView, QuickScope, RowOverlap, SetupAction, SetupGuideView, SetupMilestone,
    SetupStepView, SidebarSection, SortBy, SourceTab, TabAction, TaskAction, TaskConfirmView,
    TaskGroupView, TaskMemberView, TaskNote, TaskRowView, ViewFilter, WORKSPACE_CARD_AGENT_H,
    WORKSPACE_CARD_GAP, WORKSPACE_CARD_REVIEW_H, WORKSPACE_CARD_SINGLE_H, WORKSPACE_GROUP_H,
    WORKSPACE_HEADER_H, WORKSPACE_NOTE_H, WORKSPACE_ROW_H, WorkspaceAgent, WorkspaceGroupView,
    WorkspaceLine, WorkspaceLink, WorkspaceListView, WorkspacePr, WorkspaceRowView,
    WorkspaceSection, card_height, fetch_linked_item, hidden_kind_for, looks_like_git_url,
    parse_clone_progress, parse_reference, repo_name_from_url, row_height, row_two_line,
    set_hidden_kind,
};
pub use editor::{ImageView, ImageZoom, MAX_IMAGE_ZOOM, MIN_IMAGE_ZOOM};
pub use lumen_agents::failure::{
    FailureAction as AgentFailureAction, FailureKind as AgentFailureKind,
};
pub use lumen_companion::mdns::MdnsTool;
pub use lumen_companion::pwa::TlsMode;
pub use lumen_companion::tailnet::{Diagnosis as TailnetDiagnosis, TailnetPeer};
pub use lumen_companion::tailscale::TailscaleStatus;
pub use lumen_editor::image_info::ImageInfo;
pub use lumen_editor::table::Table;
pub use lumen_integrations::forge::{ForgeTask, TaskKind};
pub use lumen_platform::updater::{Assurance, Channel, Mode};
pub use lumen_share::ImportPreview as SkillImportPreview;
pub use lumen_share::content_scan::{FileFinding, FindingKind};
pub use lumen_share::{DestinationKind, SharedLink, destination_label};
/// The persistent terminal daemon, for `lumen terminal-daemon`.
pub use lumen_terminal::daemon::{
    DaemonStatus as TerminalDaemonStatus, run as run_terminal_daemon,
    shutdown as stop_terminal_daemon, status as terminal_daemon_status,
};
pub use lumen_workspace::automations::{Automation, CatchUp, RunStatus};
pub use lumen_workspace::{open_in, worktree_sources};

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lumen_editor::diagnostics::Diagnostic;
use lumen_provider::{Effort, HarnessMode, ModelSpec, ProviderRegistry};

use lumen_core::dock::PRIMARY_GROUP;
use lumen_core::jobs::Job;
use lumen_core::timeutil::now_secs;
use lumen_core::workbench::Workbench;
use lumen_integrations::keepawake::{KeepAwakeGuard, KeepAwakeMode};

use crate::approvals::ApprovalState;
use crate::chat::MarkdownCache;
use crate::clipboard::SystemClipboard;
use crate::dap::DapState;
use crate::drag::Drag;
use crate::editor::EditorToolsState;
use crate::files::{FileTreeState, GrepJob};
use crate::lsp::DiagState;
use crate::menus::MenuSession;
use crate::model::{NEW_SESSION_TITLE, RewindBackup};
use crate::palette::QuickJob;
use crate::persist::{PersistState, default_inspector_width, default_sidebar_width};
use crate::sample::seed_sample_data;
use crate::terminal::TerminalState;
use crate::tick::ExternalPollState;
use crate::turn_machine::TurnRegistry;
use crate::types::{ContextMenuState, FocusArea, FocusedSeam, ViewerState};
use crate::util::{home_dir, tilde_display};

pub const DEFAULT_SIZE: (f32, f32) = (1568.0, 1005.0);

pub const SETTINGS_TAB: &str = "__settings__";

pub const INBOX_TAB: &str = "__inbox__";

pub const TASKS_TAB: &str = "__tasks__";

pub const PULL_REQUEST_TAB: &str = "__pull_request__";

/// A smooth scroll from `from` to `to` over `duration` seconds (`transition-all`-like glide).
#[derive(Clone, Copy, Debug)]
pub(crate) struct ScrollGlide {
    pub(crate) from: f32,
    pub(crate) to: f32,
    pub(crate) start: Instant,
    pub(crate) duration: f32,
}

impl ScrollGlide {
    /// Position at `now`, eased with the reference's 200 ms ease-in-out; `None` once finished.
    pub(crate) fn step(self, now: Instant) -> (f32, bool) {
        let elapsed = now.saturating_duration_since(self.start).as_secs_f32();
        let t = if self.duration <= 0.0 {
            1.0
        } else {
            (elapsed / self.duration).clamp(0.0, 1.0)
        };
        let eased = ease_in_out(t);
        let value = self.from + (self.to - self.from) * eased;
        (value, t >= 1.0)
    }
}

/// `cubic-bezier(0.4, 0, 0.2, 1)` (the 200 ms ease-in-out of programmatic scrolls).
pub(crate) fn ease_in_out(t: f32) -> f32 {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        1.0
    };
    if t <= 0.0 || t >= 1.0 {
        return t;
    }
    let bezier = |a: f32, b: f32, s: f32| {
        let inv = 1.0 - s;
        3.0 * inv * inv * s * a + 3.0 * inv * s * s * b + s * s * s
    };
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if bezier(0.4, 0.2, mid) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bezier(0.0, 1.0, 0.5 * (lo + hi)).clamp(0.0, 1.0)
}

pub struct State {
    pub(crate) sessions: Vec<Session>,
    pub(crate) active: usize,
    pub(crate) draft: String,
    pub(crate) cursor: usize,
    pub(crate) preedit: String,
    pub(crate) search_preedit: String,
    pub(crate) search: String,
    /// A policy the settings only display, set by the `settings-managed` scene. It can add locks
    /// on screen; it never replaces or loosens the system policy.
    pub(crate) scene_policy: Option<Arc<lumen_common::admin_policy::AdminPolicy>>,
    pub(crate) searching: bool,
    pub(crate) picker: PickerKind,
    pub(crate) picker_index: usize,
    providers: Arc<ProviderRegistry>,
    pub(crate) provider: String,
    pub(crate) model: String,
    pub(crate) effort: Effort,
    pub(crate) mode: HarnessMode,
    pub(crate) status: StatusMessage,
    pub(crate) info: workspace_info::WorkspaceInfo,
    pub(crate) selection: selection::SelectionState,
    pub(crate) scroll_up: f32,
    chat_scroll_extra: Cell<f32>,
    pub(crate) chat_extras: chat_extras::ChatExtras,
    pub(crate) model_catalog: model_catalog::ModelCatalogState,
    /// Code blocks whose lines wrap, keyed by view-chosen block key; owned by `code_wrap_session`, never persisted.
    code_wrap_blocks: HashSet<String>,
    code_wrap_session: String,
    /// Transcripts removed by `/rewind`, newest last, so a rewind can be restored.
    rewind_backups: Vec<RewindBackup>,
    /// Measured (content, visible) height of the worker sheet output, set by the view; 0 until reported.
    worker_sheet_metrics: Cell<(f32, f32)>,
    extents: extents::ScrollExtents,
    transcript_last_total: Cell<f32>,
    transcript_last_view: Cell<f32>,
    transcript_last_session: RefCell<String>,
    pub(crate) viewport: (f32, f32),
    pub(crate) sidebar_open: bool,
    /// The user opened the sidebar in a window narrow enough to fold it.
    pub(crate) sidebar_peek: bool,
    /// The inspector drawer of a window too narrow for an inspector column is showing.
    pub(crate) inspector_peek: bool,
    pub(crate) inspector_open: bool,
    pub(crate) inspector_wide: bool,
    pub(crate) sidebar_width: f32,
    inspector_width: f32,
    pub(crate) pointer: (f32, f32),
    pub(crate) sidebar_scroll: usize,
    /// The pointer drag in progress: a resize or a carried tab.
    pub(crate) drag: Drag,
    /// Lane and card keys the views registered for board drags.
    pub(crate) board_spots: kanban::BoardSpots,
    /// Every tab, pane and focus fact in one value; the centre view is derived from it.
    pub(crate) bench: Workbench,
    focused_seam: Option<FocusedSeam>,
    /// Key of the element a shortcut asks the window to focus (`AppSpec::focus_request`).
    pub(crate) pending_focus_key: Option<String>,
    /// Expanded split pane, drawn over the whole dock card until collapsed.
    pub(crate) expanded_group: Option<u32>,
    pending_window_command: Option<lumen_input::WindowCommand>,
    pub(crate) context_menu: Option<ContextMenuState>,
    pub(crate) menu: MenuSession,
    pub(crate) clipboard: Box<dyn Clipboard>,
    pub(crate) worker_sheet: Option<u32>,
    pub(crate) worker_sheet_scroll: f32,
    pub(crate) files_scroll: usize,
    pub(crate) viewer: Option<ViewerState>,
    /// Image viewer controls: zoom, pan, rotation, checkerboard, playback frame.
    pub(crate) image_view: ImageView,
    pub(crate) viewer_scroll: f32,
    pub(crate) viewer_preview: bool,
    /// Markdown preview side by side with the source in the viewer.
    pub(crate) viewer_split_preview: bool,
    /// Serial of the editor reveal flash (a link opened an already-visible document).
    pub(crate) editor_reveal_flash: Option<u64>,
    /// Serial of the terminal pane focus rim flash.
    pub(crate) pane_focus_serial: u64,
    /// Serial of the chat composer glow (text handed to the composer to finish).
    pub(crate) composer_glow: Option<u64>,
    /// Smooth scroll to the settings target (`behavior: 'smooth'`, 200 ms ease-in-out).
    pub(crate) settings_glide: Option<ScrollGlide>,
    /// Set once a named scene was applied: scrolls jump instead of gliding, so a scene renders
    /// the same at any frame time.
    pub(crate) scene_snap_scrolls: bool,
    /// Why the running scene could not be built; a headless run fails with it.
    pub(crate) scene_failure: Option<String>,
    /// Set once a named scene was applied: what the host would answer (toolchain probes, the
    /// shell's window title) is replaced by fixed values, so a scene renders the same anywhere.
    pub(crate) scene_fixed: bool,
    /// The login shell's answer this window last read keys and logins after
    /// (`lumen_common::proc::login_env::generation`).
    pub(crate) login_env_seen: u64,
    /// Smooth scroll of the code viewer to a jumped symbol.
    pub(crate) viewer_glide: Option<ScrollGlide>,
    /// Workspace the reveal action brought into view: path, when, serial.
    pub(crate) workspace_reveal: Option<(String, Instant, u64)>,
    workspace_reveal_serial: u64,
    pub(crate) agents: Vec<AgentRun>,
    pub(crate) selected_agent: Option<u32>,
    agent_sessions: HashMap<u32, String>,
    agent_workspaces: HashMap<u32, PathBuf>,
    /// External CLI agent catalog: detection, launch settings, sessions and failures.
    agent_launch: agent_launch::AgentLaunchState,
    /// External agent status: hooks, OSC 7501, title/process fallback and installer state.
    agent_status: agent_status::AgentStatusTracker,
    /// External session history, usage rollups and rate-limit readings.
    agent_history: agent_history::AgentHistoryState,
    /// Composer voice dictation: backends, recording/transcription pipeline and input level.
    dictation: dictation::DictationState,
    pub(crate) approval_mode: ApprovalMode,
    pub(crate) keepawake_mode: KeepAwakeMode,
    keepawake_guard: Option<KeepAwakeGuard>,
    pub(crate) notifications: bool,
    pub(crate) sample_data: bool,
    /// A headless state (CLI, remote, daemon): desktop-only startup and tick work stays off.
    headless: bool,
    pub(crate) theme_dark: bool,
    pub(crate) hovered: Option<String>,
    /// An OS drag is hovering the sidebar with a folder: the drop overlay shows.
    os_drop_sidebar_hover: bool,
    hover_since: Option<Instant>,
    /// Dock seam the pointer rests over and when it entered, for the 200ms gutter delay.
    seam_hover: Option<(String, Instant)>,
    seam_hover_lit: bool,
    tooltip_shown: bool,
    /// The tooltip was pinned by a scene or test, so a snapshot keeps it (see `prime_tooltip`).
    tooltip_pinned: bool,
    pub(crate) settings_scroll: f32,
    /// Settings page navigation, search, preferences and the state of its panes.
    pub(crate) settings_ui: SettingsUi,
    pub(crate) inbox_scroll: usize,
    /// Tasks page, pull/merge request page and checks panel.
    pub(crate) forge: forge_pages::ForgeUi,
    /// Bots: the list, the Bots pane state, the templates dialog and the running connectors.
    pub(crate) bots: bots_ui::BotsUi,
    /// Full pages (Stats, Session history, Artifacts, Skills) and the accounts/profiles state.
    pub(crate) pages: pages::Pages,
    /// The evidence ledger: what each chat ran, changed and spent.
    pub(crate) evidence: evidence::EvidenceState,
    /// The live device screen on the Mobile page.
    pub(crate) emulator_screen: emulator_screen::ScreenUi,
    pub(crate) orchestration: orchestration::OrchestrationUi,
    pub(crate) expanded_details: HashSet<String>,
    pub(crate) vim_mode: bool,
    pub(crate) format_on_save: bool,
    /// The model was chosen for the person, so a failed login probe may move it.
    pub(crate) model_auto: bool,
    /// The person picked the entry without tools; do not move it at the next start.
    pub(crate) chat_only_picked: bool,
    pub(crate) hide_turn_diffs: bool,
    /// The JSON and YAML language servers may download schemas.
    pub(crate) remote_schemas: bool,
    pub(crate) lsp_diagnostics: Vec<lumen_editor::editor_tools::LspDiagnostic>,
    search_cache: RefCell<Option<(String, u64, Vec<usize>)>>,
    /// Slow commands (git, shell, forge, browser) running off the UI thread.
    tasks: Vec<tasks::Task>,
    held_wait: Option<agent_detach::HeldWait>,
    /// Issuer of the task continuation that is running right now, if any.
    task_origin: Option<tasks::TaskOrigin>,
    /// Automation precheck running off the UI thread, with the automation it belongs to.
    automation_job: Option<(Job<Result<(), String>>, Automation)>,
    /// Automation runs launched and not yet seen finishing (watched until completed or failed).
    automation_inflight: Vec<automation::InflightRun>,
    quick_job: Option<QuickJob>,
    grep_job: Option<GrepJob>,
    /// Workspace search panel: fields, streaming results, replace checkpoint.
    search_panel: workspace_search::SearchPanel,
    index_runner: fn(&Path) -> lumen_workspace::quick::QuickIndex,
    browser_profile: Option<lumen_integrations::browser::BrowserProfile>,
    /// Browser panel state (address bar, tabs, find, logs, device).
    pub(crate) browser_ui: BrowserUi,
    pub(crate) editor: Option<lumen_editor::editor::EditorState>,
    pub(crate) edit_mode: bool,
    pub(crate) plugins: Vec<lumen_workspace::plugins::Plugin>,
    /// Format-2 plugin runtime, consent and live UI state.
    pub(crate) plugin_host: plugin_host::PluginHost,
    pub(crate) automations: lumen_workspace::automations::AutomationStore,
    pub(crate) projects: lumen_workspace::projects::ProjectStore,
    /// The project whose delete button was pressed once and waits for the second press.
    pub(crate) project_delete_armed: Option<String>,
    data_dir: PathBuf,
    /// Markdown notes in the workspace `.lumen/notes` folder.
    notes: notes::NotesState,
    /// First-run onboarding card and its seen marker.
    onboarding: OnboardingState,
    pub(crate) spend: spend_limit::SpendPause,
    /// Update check state for the About pane.
    updates: updates::UpdatesState,
    /// Platform services: updater flow, telemetry, crash dialog, local IPC.
    platform: platform::PlatformState,
    /// Product dialogs: shortcut sheet, what's new, update, trust, confirm, export, notifications,
    /// large paste.
    overlay_dialogs: OverlayDialogs,
    /// Crash record left by the previous run, shown on this start until dismissed.
    pub(crate) crash_report: Option<CrashReport>,
    pub(crate) picker_query: String,
    /// Recently run palette command ids (newest first), for usage ordering.
    palette_recent: Vec<String>,
    pub(crate) quick_results: Vec<String>,
    /// `#` workspace symbol results for Quick Open.
    pub(crate) quick_symbols: Vec<lumen_workspace::quick::SymbolHit>,
    quick_symbol_loading: bool,
    quick_symbol_error: Option<lumen_workspace::quick::SymbolSearchError>,
    quick_symbol_job: Option<palette::QuickSymbolJob>,
    pub(crate) jump_results: Vec<JumpEntry>,
    pub(crate) jump_filter: JumpFilter,
    /// The Jump palette's Filter menu is open.
    pub(crate) jump_filter_open: bool,
    quick_index: lumen_workspace::quick::QuickIndex,
    quick_root: Option<PathBuf>,
    quick_refresh_attempted: bool,
    recent_files: Vec<String>,
    recent_workspaces: Vec<String>,
    pub(crate) inbox: Vec<InboxEntry>,
    pub(crate) notify: notify::NotifyState,
    muted_workspaces: Vec<String>,
    workspace_meta: HashMap<String, WorkspaceMeta>,
    /// Saved sessions of workspaces that are not open right now.
    workspace_sessions: HashMap<String, persist::WorkspaceSession>,
    /// A workspace was explicitly entered (or restored): leaving it saves a snapshot.
    workspace_attached: bool,
    restore_scroll: Option<f32>,
    draft_dirty: bool,
    pub(crate) fields: composer_field::FieldAux,
    /// Context accounting cache, project memory cache and the manual compaction flag.
    context: context_info::ContextState,
    /// Images staged in the composer for the next user turn.
    pending_images: Vec<lumen_provider::ImageAttachment>,
    /// Unsent input of the sessions that are not on screen.
    pub(crate) parked_drafts: Vec<draft::ParkedDraft>,
    /// The workspace todo list shown above the composer.
    todos: Vec<lumen_provider::todo::TodoItem>,
    todos_stamp: Option<(PathBuf, Option<std::time::SystemTime>)>,
    last_autosave: Instant,
    pub(crate) terminal_error: Option<String>,
    pub(crate) diagnostics: Vec<Diagnostic>,
    dap: DapState,
    session_nav: session_nav::SessionNav,
    /// Workspace list, new-workspace and cleanup dialogs, ports, quick commands, blame.
    nav: workspaces::NavState,
    /// Desktop pet feature gate, visibility and animation frame.
    pet: pet::PetState,
    /// Keymap, shortcut recording, closed-tab stack and UI zoom.
    keys: keymap::KeyState,
    /// Bound for git and worktree helper commands run in the workspace ([`git::WORKSPACE_SHELL_TIMEOUT`]).
    pub(crate) shell_timeout: Duration,
    external: ExternalPollState,
    /// Fingerprint of the hook file the user was last told about (see `hooks_trust`).
    hooks_announced: Option<String>,
    mcp_announced: Option<String>,
    /// Long file operations in flight (delete, copy), cancellable.
    file_jobs: Vec<file_jobs::FileJob>,
    /// Where `/rm` moves files; `None` when this system has no trash.
    trash_dir: Option<PathBuf>,
    /// The last path `/rm` moved to the trash (`/undelete` puts it back).
    last_trashed: Option<file_trash::Trashed>,
    /// A permanent delete waiting for its second `/rm` (path, when it was asked for).
    delete_armed: Option<(PathBuf, Instant)>,
    /// Sessions removed by the latest delete, kept until [`session_undo::UNDO_WINDOW`] ends.
    deleted_sessions: Option<session_undo::DeletedSessions>,
    /// Things startup repaired or migrated that the user should read (shown as a system note once
    /// the first session exists).
    notices: Vec<String>,
    approval: ApprovalState,
    /// Per-turn file checkpoints and pending file restore.
    checkpoints: checkpoints::CheckpointState,
    /// Last response headers from a provider turn (rate limit, retry, request id).
    provider_headers: provider_headers::ProviderHeadersState,
    /// Off-thread clipboard image export result.
    clipboard_image: clipboard_image::ClipboardImage,
    /// Open native file chooser behind the composer's + button.
    attach_picker: attach_picker::AttachPicker,
    /// Slash suggestion popover selection and dynamic row cache.
    slash_popup: slash_popup::SlashPopupState,
    mention_popup: chat_mention::MentionPopupState,
    lightbox: image_lightbox::LightboxState,
    tree: FileTreeState,
    store: PersistState,
    pub(crate) windows: window_registry::WindowsState,
    diag: DiagState,
    turn: TurnRegistry,
    term: TerminalState,
    /// Terminal state for split panes other than the pane currently synced into `term`.
    pub(crate) term_panes: std::collections::BTreeMap<u32, TerminalState>,
    /// Terminals of the workspaces that are not shown; they keep running.
    pub(crate) parked_terminals: terminal::ParkedTerminals,
    /// A paste into a terminal agent waiting for its Enter.
    pub(crate) handoff: agent_handoff::HandoffState,
    floating: terminal::FloatingTerminalState,
    tools: EditorToolsState,
    scm: ScmState,
    markdown_cache: MarkdownCache,
    pub(crate) cwd: PathBuf,
    pub(crate) total_tokens: u64,
    pub(crate) total_cost: f64,
    counter: u64,
    agent_counter: u32,
    /// Fields each owner adds to the state (`<owner>_parts.rs`).
    #[allow(dead_code, reason = "read once an owner adds a field to its `Ext`")]
    pub(crate) parts: owner_state::OwnerStates,
}

/// A summary for diagnostics: `State` owns threads, channels and a PTY that have no useful `Debug`.
impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State")
            .field("sessions", &self.sessions.len())
            .field("active", &self.active)
            .field("busy", &self.busy())
            .field("status", &self.status)
            .field("cwd", &self.cwd)
            .field("agents", &self.agents.len())
            .finish_non_exhaustive()
    }
}

fn sample_data_flag_enabled(raw: Option<&str>) -> bool {
    matches!(
        raw.map(|value| value.trim().to_ascii_lowercase())
            .as_deref(),
        Some("1" | "true" | "yes" | "on")
    )
}

pub fn default_data_dir() -> PathBuf {
    lumen_provider::lumen_data_dir()
}

impl State {
    /// Opens the store in the default data dir (reads and merges the persisted sessions);
    /// deliberately not `Default`, which would hide that disk read.
    #[allow(
        clippy::new_without_default,
        reason = "`new` reads and merges the stored sessions; `Default` would hide that disk read"
    )]
    pub fn new() -> Self {
        Self::new_with_data_dir(default_data_dir())
    }

    /// The desktop app's state: [`State::new`] with saves coalesced and written from `tick`
    /// (and on drop) instead of synchronously at every request.
    pub fn desktop() -> Self {
        let data_dir = default_data_dir();
        // Before the first language lookup: the OS probe is a process spawn.
        if !platform::launched_headless() {
            i18n::seed_os_language(&data_dir);
            view_jobs::enable();
        }
        let mut state = Self::desktop_in(data_dir, None, false);
        // Snapshot, tree and script runs are tools, not an app instance: no endpoint, no crash
        // dialog, no consumed install record.
        if !platform::launched_headless() {
            state.settings_ui.watch_os();
            state.adopt_launch_folder();
            state.start_platform_services(true);
            state.mobile_arm_restore();
            state.agent_updates_arm();
            // Installed agent CLIs are listed the first time a menu asks for them.
            state.refresh_agent_clis();
            state.notice_unsaved_backups();
        }
        state
    }

    /// [`State::desktop`] over an explicit data directory and, when given, workspace, so a
    /// hermetic run (the scene determinism tests) never reads or writes the user's data nor
    /// scans the directory it was started from. `seed_data` fills a first run with the seeded
    /// sessions the way `LUMEN_SEED_DATA=1` does; the variable still applies too.
    pub fn desktop_in(data_dir: PathBuf, workspace: Option<PathBuf>, seed_data: bool) -> Self {
        let mut state = Self::open(data_dir, false, seed_data, workspace);
        state.store.save_debounce = persist::SAVE_DEBOUNCE;
        // Only the desktop app starts language servers by itself.
        state.tools.lsp_auto = true;
        state.enable_nav_scans();
        state.arm_first_run_onboarding();
        state
    }

    /// Whether this process is the one that runs the data directory's background services.
    pub(crate) fn runs_background_services(&self) -> bool {
        self.bots.runs_services()
    }

    /// Enable or disable external queues (CLI queue, companion approvals, and
    /// scheduled automations) while ticking this state. Headless one-shot CLI
    /// runs disable it so they never consume desktop work.
    pub fn set_external_polling(&mut self, enabled: bool) {
        self.external.enabled = enabled;
        // The daemon asks for this and may run connectors; a one-shot command gives it up.
        self.bots.set_background(enabled);
    }

    /// Mark this state as a headless writer that only persists sessions. Its saves merge
    /// into the shared store instead of replacing desktop settings, drafts and tabs.
    pub fn set_session_only_writer(&mut self, enabled: bool) {
        self.store.session_only_writer = enabled;
    }

    pub fn new_with_data_dir(data_dir: PathBuf) -> Self {
        Self::open(data_dir, false, false, None)
    }

    /// Opens the store for a headless run (CLI, SSH remote, daemon). Same sessions and saved
    /// settings as [`State::new`], but desktop-only startup is skipped: no file-tree scan or git
    /// status job, no terminal restore, no notes/draft/viewer restore, and tick skips the desktop
    /// panels (workspace footer, notes, pet). Those jobs would otherwise delay the first prompt.
    pub fn headless() -> Self {
        Self::headless_with_data_dir(default_data_dir())
    }

    /// [`State::headless`] for an explicit data directory.
    pub fn headless_with_data_dir(data_dir: PathBuf) -> Self {
        Self::open(data_dir, true, false, None)
    }

    fn open(
        data_dir: PathBuf,
        headless: bool,
        seed_data: bool,
        workspace: Option<PathBuf>,
    ) -> Self {
        let mut state = Self::blank(data_dir);
        lumen_platform::logging::startup_mark("state_blank");
        state.install_integration_credentials();
        state.install_worktree_env();
        if let Some(workspace) = workspace {
            state.cwd = workspace;
        }
        state.headless = headless;
        if !state.load() {
            state.seed_first_run(seed_data);
        }
        lumen_platform::logging::startup_mark("state_loaded");
        state.finish_startup();
        lumen_platform::logging::startup_mark("state_finished");
        state.sync_agent_tools();
        if !headless {
            // Snapshot and script runs of the app are tools: they start no connectors.
            state.bots.set_background(!platform::launched_headless());
            state.apply_window_startup_requests();
            let cwd = state.cwd.clone();
            state.windows.register(&cwd);
        }
        state
    }

    /// Every field at its default, nothing read from disk but the provider registry.
    #[allow(
        clippy::too_many_lines,
        reason = "one initialiser per field; a split would only move the list"
    )]
    fn blank(data_dir: PathBuf) -> Self {
        // Read before the registry: an answer that arrives while it is built is looked at again.
        let login_env_seen = lumen_core::proc::login_env::generation();
        let providers = Arc::new(ProviderRegistry::discover_in(&data_dir));
        let bots = bots_ui::BotsUi::new(&data_dir);
        let persist_path = data_dir.join(lumen_core::paths::SESSIONS_FILE);
        let log_path = data_dir.join(lumen_core::paths::SESSIONS_LOG_FILE);
        Self {
            sessions: Vec::new(),
            active: 0,
            draft: String::new(),
            cursor: 0,
            preedit: String::new(),
            search_preedit: String::new(),
            search: String::new(),
            scene_policy: None,
            searching: false,
            picker: PickerKind::None,
            picker_index: 0,
            providers,
            provider: String::new(),
            model: String::new(),
            effort: Effort::High,
            mode: HarnessMode::Build,
            status: StatusMessage::ready(),
            info: workspace_info::WorkspaceInfo::default(),
            selection: selection::SelectionState::default(),
            scroll_up: 0.0,
            chat_scroll_extra: Cell::new(0.0),
            chat_extras: chat_extras::ChatExtras::default(),
            model_catalog: model_catalog::ModelCatalogState::default(),
            code_wrap_blocks: HashSet::new(),
            code_wrap_session: String::new(),
            rewind_backups: Vec::new(),
            worker_sheet_metrics: Cell::new((0.0, 0.0)),
            extents: extents::ScrollExtents::default(),
            transcript_last_total: Cell::new(0.0),
            transcript_last_view: Cell::new(0.0),
            transcript_last_session: RefCell::new(String::new()),
            viewport: DEFAULT_SIZE,
            sidebar_open: true,
            sidebar_peek: false,
            inspector_peek: false,
            inspector_open: true,
            inspector_wide: false,
            sidebar_width: default_sidebar_width(),
            inspector_width: default_inspector_width(),
            pointer: (0.0, 0.0),
            sidebar_scroll: 0,
            drag: Drag::None,
            board_spots: kanban::BoardSpots::default(),
            bench: Workbench::empty(),
            focused_seam: None,
            pending_focus_key: None,
            expanded_group: None,
            pending_window_command: None,
            context_menu: None,
            menu: MenuSession::default(),
            clipboard: Box::new(SystemClipboard),
            worker_sheet: None,
            worker_sheet_scroll: 0.0,
            files_scroll: 0,
            viewer: None,
            image_view: ImageView::default(),
            viewer_scroll: 0.0,
            viewer_preview: false,
            viewer_split_preview: false,
            editor_reveal_flash: None,
            pane_focus_serial: 0,
            composer_glow: None,
            settings_glide: None,
            scene_snap_scrolls: false,
            scene_failure: None,
            scene_fixed: false,
            login_env_seen,
            viewer_glide: None,
            workspace_reveal: None,
            workspace_reveal_serial: 0,
            agents: Vec::new(),
            selected_agent: None,
            agent_sessions: HashMap::new(),
            agent_workspaces: HashMap::new(),
            agent_launch: agent_launch::AgentLaunchState::new(&data_dir),
            agent_status: agent_status::AgentStatusTracker::new(&data_dir),
            agent_history: agent_history::AgentHistoryState::default(),
            dictation: dictation::DictationState::default(),
            approval_mode: ApprovalMode::Ask,
            keepawake_mode: KeepAwakeMode::Off,
            keepawake_guard: None,
            notifications: false,
            sample_data: false,
            headless: false,
            theme_dark: true,
            hovered: None,
            os_drop_sidebar_hover: false,
            hover_since: None,
            seam_hover: None,
            seam_hover_lit: false,
            tooltip_shown: false,
            tooltip_pinned: false,
            settings_scroll: 0.0,
            settings_ui: SettingsUi::new(&data_dir),
            inbox_scroll: 0,
            forge: forge_pages::ForgeUi::default(),
            bots,
            pages: pages::Pages::default(),
            evidence: evidence::EvidenceState::new(&data_dir),
            emulator_screen: emulator_screen::ScreenUi::default(),
            orchestration: orchestration::OrchestrationUi::default(),
            expanded_details: HashSet::new(),
            vim_mode: false,
            format_on_save: false,
            model_auto: false,
            chat_only_picked: false,
            hide_turn_diffs: false,
            remote_schemas: false,
            lsp_diagnostics: Vec::new(),
            search_cache: RefCell::new(None),
            tasks: Vec::new(),
            held_wait: None,
            task_origin: None,
            automation_job: None,
            automation_inflight: Vec::new(),
            quick_job: None,
            grep_job: None,
            search_panel: workspace_search::SearchPanel::default(),
            index_runner: lumen_workspace::quick::build_index,
            browser_profile: None,
            browser_ui: BrowserUi::default(),
            editor: None,
            edit_mode: false,
            plugins: Vec::new(),
            plugin_host: plugin_host::PluginHost::new(&data_dir),
            automations: lumen_workspace::automations::AutomationStore::default(),
            projects: lumen_workspace::projects::ProjectStore::default(),
            project_delete_armed: None,
            data_dir: data_dir.clone(),
            notes: notes::NotesState::default(),
            onboarding: OnboardingState::load(&data_dir),
            spend: spend_limit::SpendPause::default(),
            updates: updates::UpdatesState::load(&data_dir),
            platform: platform::PlatformState::new(&data_dir),
            overlay_dialogs: OverlayDialogs::load(&data_dir),
            crash_report: None,
            picker_query: String::new(),
            palette_recent: Vec::new(),
            quick_results: Vec::new(),
            quick_symbols: Vec::new(),
            quick_symbol_loading: false,
            quick_symbol_error: None,
            quick_symbol_job: None,
            jump_results: Vec::new(),
            jump_filter: JumpFilter::All,
            jump_filter_open: false,
            quick_index: lumen_workspace::quick::QuickIndex::default(),
            quick_root: None,
            quick_refresh_attempted: false,
            recent_files: Vec::new(),
            recent_workspaces: Vec::new(),
            inbox: Vec::new(),
            notify: notify::NotifyState::new(),
            muted_workspaces: Vec::new(),
            workspace_meta: HashMap::new(),
            workspace_sessions: HashMap::new(),
            workspace_attached: false,
            restore_scroll: None,
            draft_dirty: false,
            pending_images: Vec::new(),
            parked_drafts: Vec::new(),
            todos: Vec::new(),
            todos_stamp: None,
            fields: composer_field::FieldAux::new(),
            context: context_info::ContextState::default(),
            last_autosave: Instant::now(),
            terminal_error: None,
            diagnostics: Vec::new(),
            dap: DapState::default(),
            session_nav: Default::default(),
            nav: workspaces::NavState::new(&data_dir),
            pet: pet::PetState::new(&data_dir),
            keys: keymap::KeyState::load(&data_dir),
            shell_timeout: git::WORKSPACE_SHELL_TIMEOUT,
            external: ExternalPollState::default(),
            hooks_announced: None,
            mcp_announced: None,
            file_jobs: Vec::new(),
            // Tests must never touch the real Trash.
            trash_dir: if cfg!(test) {
                Some(data_dir.join("trash"))
            } else {
                file_trash::default_trash_dir()
            },
            last_trashed: None,
            delete_armed: None,
            deleted_sessions: None,
            notices: Vec::new(),
            approval: ApprovalState::new(),
            checkpoints: checkpoints::CheckpointState::new(&data_dir),
            provider_headers: provider_headers::ProviderHeadersState::default(),
            clipboard_image: clipboard_image::ClipboardImage::default(),
            attach_picker: attach_picker::AttachPicker::default(),
            slash_popup: slash_popup::SlashPopupState::default(),
            mention_popup: chat_mention::MentionPopupState::default(),
            lightbox: image_lightbox::LightboxState::default(),
            tree: FileTreeState::default(),
            store: PersistState::new(persist_path, log_path),
            windows: window_registry::WindowsState::new(&data_dir),
            diag: DiagState::default(),
            turn: TurnRegistry::default(),
            term: TerminalState::default(),
            term_panes: std::collections::BTreeMap::new(),
            parked_terminals: Default::default(),
            handoff: Default::default(),
            floating: terminal::FloatingTerminalState::load(&data_dir),
            tools: EditorToolsState::new(),
            scm: ScmState::default(),
            markdown_cache: RefCell::default(),
            cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            total_tokens: 0,
            total_cost: 0.0,
            counter: 0,
            agent_counter: 0,
            parts: owner_state::OwnerStates::default(),
        }
    }

    /// First run (no stored sessions): one empty session, or the seeded data when asked for.
    fn seed_first_run(&mut self, seed_data: bool) {
        let sample_data = seed_data
            || lumen_common::proc::login_env::var("LUMEN_SEED_DATA")
                .is_ok_and(|value| sample_data_flag_enabled(Some(&value)));
        if sample_data {
            self.sample_data = true;
            self.provider = connections::FIXTURE_PROVIDER.into();
            self.model = connections::FIXTURE_MODEL.into();
        }
        let (sessions, tokens, cost) = if sample_data {
            seed_sample_data()
        } else {
            (
                vec![Session {
                    id: String::new(),
                    parent_id: None,
                    title: NEW_SESSION_TITLE.into(),
                    badge: "A".into(),
                    badge_color: 0,
                    messages: Vec::new(),
                    updated: now_secs(),
                    unread: false,
                }],
                0,
                0.0,
            )
        };
        self.sessions = sessions;
        self.total_tokens = tokens;
        self.total_cost = cost;
        self.counter = self.sessions.len() as u64;
        self.ensure_session_ids();
        self.save();
    }

    /// Repair what a crash left behind and load the sidecars (draft, extensions, viewer).
    fn finish_startup(&mut self) {
        self.ensure_session_ids();
        self.accounts_ensure_loaded_at();
        i18n::set_current(self.lang());
        self.relocalize_status();
        if !self.headless {
            self.load_crash_report();
        }
        // Replies an agent in the daemon is still writing are not interrupted ones.
        let held = self.plan_held_turns();
        let lost = self.mark_lost_turns(&held);
        if self.repair_interrupted_turns(&held.running) {
            self.save();
            self.resume_interrupted_active_turn();
        } else if lost {
            // Offered for retry, never sent again by itself: the agent may have acted already.
            self.save();
        }
        let stamp = self.store_stamp();
        self.mark_sessions_synced(stamp);
        if !self.headless {
            self.load_draft_sidecar();
            self.sync_open_tabs();
        }
        self.refresh_runtime_extensions();
        self.ensure_valid_model();
        settings::install_token_source(self.data_dir.clone());
        if !self.headless {
            self.refresh_model_catalog();
        }
        self.agent_status_startup();
        self.enforce_admin_policy();
        self.report_admin_policy();
        if !self.headless {
            if self.has_restore_seed() {
                self.tree.viewer_restore_path.clear();
                self.restore_scroll = None;
                if let Some(path) = self.take_restore_next() {
                    self.open_file(&path);
                }
            } else if !self.tree.viewer_restore_path.is_empty() {
                let path = std::mem::take(&mut self.tree.viewer_restore_path);
                let scroll = self.restore_scroll.take();
                self.open_file(&path);
                self.restore_scroll = scroll;
            }
            self.refresh_files();
            self.refresh_notes();
        }
        if !self.headless {
            self.announce_pending_hooks();
            self.announce_pending_mcp();
        }
        for notice in std::mem::take(&mut self.notices) {
            self.push_system(notice);
        }
        self.join_held_turns(held);
        self.store.bench_seen = self.bench.clone();
    }

    pub fn active_index(&self) -> usize {
        self.active.min(self.sessions.len().saturating_sub(1))
    }

    pub fn active_session(&self) -> Option<&Session> {
        self.sessions.get(self.active_index())
    }

    pub(crate) fn active_session_mut(&mut self) -> Option<&mut Session> {
        let index = self.active_index();
        self.sessions.get_mut(index)
    }

    /// A session title as the interface shows it: the placeholder title of an empty session is
    /// stored in English and reads in the interface language.
    #[must_use]
    pub fn display_session_title(title: &str) -> String {
        if title == NEW_SESSION_TITLE {
            i18n::tr("shell.tabs.new_session")
        } else {
            title.to_owned()
        }
    }

    pub(crate) fn session_title(&self) -> &str {
        self.active_session()
            .map(|s| s.title.as_str())
            .unwrap_or(NEW_SESSION_TITLE)
    }

    pub fn selected_model(&self) -> Option<&ModelSpec> {
        self.providers.find(&self.provider, &self.model)
    }

    pub fn provider_label(&self) -> String {
        self.selected_model()
            .map(|m| m.provider_label.clone())
            .unwrap_or_else(|| self.provider.clone())
    }

    pub fn model_label(&self) -> String {
        if let Some(label) = self.remote_model_label() {
            return label;
        }
        self.selected_model()
            .map(|m| m.label.clone())
            .unwrap_or_else(|| self.model.clone())
    }

    pub fn cwd_display(&self) -> String {
        tilde_display(&self.cwd, home_dir().as_deref())
    }

    /// Display a path with a leading home directory shortened to `~`.
    pub fn tilde_path(&self, path: &str) -> String {
        tilde_display(Path::new(path), home_dir().as_deref())
    }

    pub(crate) fn home(&mut self) {
        let left = self.draft_key();
        self.active = 0;
        self.follow_draft(&left);
        self.picker = PickerKind::None;
        self.scroll_up = 0.0;
        self.chat_scroll_extra.set(0.0);
        self.set_focus(FocusArea::Chat);
        self.set_focused_group(PRIMARY_GROUP);
        self.save();
    }
}
