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

// Wired ahead of the code that moves here; drop a line once the crate uses it.
use lumen_agent_status as _;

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
mod agent_launch_plan;
mod agent_maintain;
mod agent_registry;
mod agent_scenes;
mod agent_session_list;
pub use agent_session_list::{AGENT_SESSION_PAD_Y, AGENT_SESSION_ROW_H};
mod agent_status;
mod agent_surface;
mod agents;
mod app_menu;
mod app_menu_native;
pub mod approval_reading;
mod approval_reply;
pub use lumen_provider::approval_risk;
mod approval_rules;
mod approval_steer;
mod approval_summary;
mod approvals;
mod artifacts;
mod attach_picker;
mod attachments;
mod attention;
pub mod attention_list;
mod authorship;
mod automation;
mod automations_ui;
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
mod starter_tasks;
mod turn_stall;
pub use lumen_common::sandbox::Level as CommandSandboxLevel;
mod common;
mod composer_field;
mod connections;
mod context_info;
mod crash;
mod dap;
mod dashboard;
pub mod data_removal;
mod deep_links;
mod dictation;
mod dock;
mod draft;
mod drag;
mod model_catalog;
pub mod profile_backup;
pub mod safe_mode;
pub use self::settings::{
    QuickEditor, QuickEditorError, QuickEditorField, build_quick_command, quick_matches,
};
pub use settings::{EditorPreview, PreviewLine};
mod user_input_cards;
pub use drag::WorkspaceDropZone;
mod continue_in;
mod cost;
mod editor;
pub mod editor_files_parts;
mod emulator_screen;
mod errors;
mod evidence;
mod extents;
mod file_jobs;
mod files;
pub mod fixup_parts;
mod forge;
mod forge_pages;
mod git;
pub mod git_parts;
mod goal_check;
mod groups;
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
mod pane_kinds;
mod pane_prefs;
mod panes;
mod perf_notices;
mod persist;
mod pet;
#[cfg(test)]
mod picker_tests;
pub mod pixel_parts;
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
pub use cost::{BreakTotal, UsageParts, UsageSummary};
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
pub use self::agent_maintain::AgentCommandPrompt;
pub use self::agent_registry::{RegistryRow, RegistryStatus};
pub use self::agent_surface::{AgentSurface, chat_provider_for};
pub use self::agents::AgentRole;
pub use self::agents::AgentRun;
pub use self::agents::RunState;
pub use self::app_menu::{AppMenuAction, AppMenuId, AppMenuItem, AppMenuState};
pub use self::approval_reply::{APPROVAL_REPLY_KEY, QUESTION_TYPED_PREFIX};
pub use self::approval_summary::{ApprovalSummary, Undo};
pub use self::approvals::ApprovalMode;
pub use self::artifacts::{ARTIFACTS_SHOWN, Artifact, ArtifactActionFilter, ArtifactPreview};
pub use self::attachments::COMPOSER_CHIPS_H;
pub use self::bots_ui::{AgentChoice, BotChatRow, BotPage, BotPrefs, BotRow, TemplatesUi};
pub use self::browser::suggest::{AddressSuggestion, MAX_SUGGESTIONS, suggest};
pub use self::errors::{ErrorAction, split_error_detail};
pub use self::goal_check::GoalStatus;
pub use self::plugin_catalog::{
    Gallery as PluginGallery, GalleryAction, GalleryRow, GallerySource,
};
pub use self::plugin_host::{
    DetailCapability, DetailSetting, DetailSettingKind, DockPanel as PluginDockPanel, PluginDetail,
    PluginStatusItem, Surface as PluginSurface, SurfaceView as PluginSurfaceView,
    UreqNet as PluginNet,
};
pub use self::remote_hosts::ssh_dialog::{SshField, SshForm, SshFormError, parse_ssh_port};
pub use self::sidebar_plan::{
    BOT_CHAT_H, BOT_GAP, BOT_ROW_H, BOTS_HEAD_H, BOTS_RULE_H, TASK_SIDEBAR_ROW_H,
};
pub use self::starter_tasks::Starter;
pub use self::user_input_cards::{MIN_SECRET_CHARS, secret_field_key};
pub use self::workspaces::port_forward::{
    ForwardError, ForwardField, ForwardForm, PortForward, PortsDialog, parse_forward,
    safe_local_port,
};
pub use lumen_agent_history::workspace_sessions::{AgentSessionEntry, discover_agent_sessions};
pub use lumen_agent_status::{
    AGENT_AUTH_BLOCK_QUIET_MS, AGENT_DONE_QUIET_MS, AgentOutcome, AgentStatusRow, AgentStatusState,
    AgentStatusStore, ConfigStyle, DotState, GATE_EVERYWHERE, GATED_AGENTS,
    HOOK_SILENCE_BEFORE_PROGRAM_STATUS_FALLBACK_MS, HookUpdate, InstallState, InstallStatus,
    InstallerSpec, MANAGED_AGENTS, ProgramStatusFacet, StatusOrigin, StatusPayload,
    StatusTransition, SubagentRow, agent_hooks_dir, install_all, remove_all, status_all, user_home,
};
pub use lumen_agents::cli_status::AgentCliStatus;
pub use lumen_agents::maintain::CommandKind as AgentCommandKind;
pub use lumen_agents::{AGENTS as AGENT_CLIS, AgentSpec as AgentCliSpec, spec as agent_spec};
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
pub use self::automations_ui::{
    AUTOMATION_ZONES, AutomationField, AutomationPreset, AutomationRunRow, AutomationTab,
};
pub use self::browser::{
    BrowserBookmark, BrowserLogTab, BrowserMenuAction, BrowserOverlay, BrowserUi, FrozenTab,
    LinkAsk, PickMode,
};
pub use self::browser::{BrowserChrome, DESIGN_NOTE_KEY};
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
pub use self::dictation::{DictationEngine, DictationLanguage, DictationPhase};
pub use self::editor::CellEditView;
pub use self::editor::{
    BarAction, BarField, BarKind, BarView, BpRow, COMPLETION_ROWS, Category, CompletionRow,
    CompletionView, ConsoleLine, DebugView, EDITOR_BAR_ERROR_H, EDITOR_BAR_H, EDITOR_FOOTER_H,
    EditPrompt, EditorBar, EditorDecor, EditorFooter, EditorMarks, EditorStatusPicker,
    EditorTabInfo, Frame, HoverPopup, InlayHintSpan, LineSpan, LspMenuRow, LspMenuView, MENU_ROWS,
    MdBlock, MdLine, MdLineKind, MdSpan, MdStyle, PROBLEM_ROW_H, PROBLEM_ROWS, PendingAction,
    Phase, ProblemRow, PromptChoice, Section, SemanticClass, SemanticSpan, SignaturePopup,
    SplitView, Squiggle, SymbolPicker, SymbolRow, ThreadRow, VarRow, WatchRow, layout_markdown,
};
pub use self::extents::ScrollRegion;
pub use self::files::{FileInlineView, FileTreeEntry, InlineMode, OpenInApp, SelectMode};
pub use self::forge_pages::{
    CheckLog, ChecksPanel, PrDiff, PrDraft, PrDraftTarget, PrEditField, PrEditScope, PrEditor,
    PrFileView, PrFilesState, PrLifecycle, PrLoad, PrPage, PrTab, ProjectCellEdit,
    ProjectInputFocus, ProjectsPage, ReactSpot, TaskKindFilter, TaskRepo, TaskSourceFilter,
    TaskStateFilter, TasksPage,
};
pub use self::git::{
    ChangeScope, InspectorTab, NoticeKind, PrimaryKind, ROW_H, ReviewNotes, SECTION_H, ScmAction,
    ScmBusy, ScmConfirm, ScmField, ScmLoad, ScmMenu, ScmMenuItem, ScmNotice, ScmPrimary, ScmRow,
    ScmState, ScopeFiles,
};
pub use self::git::{OperationKind, OperationStep, ScmDepth};
pub use self::history::{HistoryRange, HistoryRow};
pub use self::history_cli::CliSessionRow;
pub use self::image_lightbox::LightboxView;
pub use self::kanban::{Board, CardDragView};
pub use self::keymap::{ShortcutConflict, ShortcutGroup, ShortcutRow, ZOOM_MAX, ZOOM_MIN};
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
pub use lumen_dictation::detect::{DictationBackends, Recorder, RecorderKind};
pub use lumen_editor::code_scan::{Carry, Syntax, indent_guides, indent_unit};
pub use lumen_editor::debug::store::{BpMark, BpSpec, FunctionBp};
pub use lumen_git::authorship::{AuthorFilter, LineAuthor};
pub use lumen_git::conflict::{
    CONFLICT_HEAD_H, CONFLICT_LINE_H, ConflictBlock, ConflictChoice, ConflictLoad, ConflictRow,
    ConflictView,
};
pub use lumen_git::diff::{
    CompareText, DRAFT_H, DiffFile, DiffLayout, DiffLine, DiffLoad, DiffRow, DiffSource, DiffView,
    DraftAnchor, FOLD_H, HUNK_H, ImageDiff, LINE_H, LineKind, NOTE_H, QUOTE_LINE_H,
};
pub use lumen_git::notes::{NoteSide, ReviewNote};
pub use lumen_git::scm::graph::{BottomPiece, GraphRow, LANE_COLORS, TopPiece};
pub use lumen_git::scm::history::{
    BranchEdit, BranchInfo, CommitDetail, CommitRef, CommitRow, DepthConfirm, FailureKind,
    HistoryLoad, PrDialog, PrField, Recovery, RecoveryAction, RefKind, ScmView, StashEntry,
};
pub use lumen_git::scm::{BranchCompare, ScmArea, ScmEntry, ScmKind, ScmSnapshot};
pub use lumen_git::status::GitMark;
pub use lumen_i18n::Language;
pub use lumen_integrations::browser::ops::{BrowserClearKind, DesignPick};
pub use lumen_integrations::forge::merge_state::{
    AutoMerge, MergeButton, MergeDecision, MergeTone, ReviewKind, merge_decision, review_kind,
};
pub use lumen_integrations::forge::query::{QueryState, TaskQuery, parse_task_query};
pub use lumen_keymap::menu_nav::MenuCursor;
pub use lumen_keymap::table::{
    ACTIONS as KEYMAP_ACTIONS, Category as ShortcutCategory, Scope as ShortcutScope,
};
pub use lumen_keymap::{KEYBINDINGS_FILE, Keymap};
/// Lower-crate error or reason text in the UI language, for a field a view shows directly.
/// The stored text stays English.
#[must_use]
pub fn localized_error(raw: &str) -> String {
    lumen_i18n::error_text::localize(raw)
}
pub use self::emulator_screen::{EmulatorScreen, ScreenFrame};
pub use self::evidence::{CheckKind, Claim, EvidenceItem, EvidenceRecord, Verdict};
pub use self::model_routing::RoutedWork;
pub use self::orchestration::{
    ORCHESTRATION_AGENTS, ORCHESTRATION_STARTERS, OrchestrationNumber, OrchestrationStarter,
    orchestration_agent_for, orchestration_next_agent,
};
pub use self::os::shift_prefix;
pub use self::overlay_dialogs::{
    ConfirmFocus, ConfirmKind, ConfirmState, ExportDialog, LargePaste, NotificationCard,
    OverlayDialogs, ShortcutsSheet, TrustChange, TrustGate, TrustItem, TrustKind, TrustState,
    UpdateDialog, WORKSPACE_COLORS, WorkspaceDetails,
};
pub use self::palette::PaletteCommand;
pub use self::palette_sources::JumpFilter;
pub use self::pane_kinds::PageKind;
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
pub use self::scenes::{SCENE_GROUPS, SceneBuilder, group_scenes, scenes};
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
    TERMINAL_SCROLLBACK_CHOICES, TerminalFontFamily, TerminalSchemeColors, ThemeFile, ToolProbe,
    WorkspaceMcpTrust, quote_word, search_settings, settings_row_shown, split_words,
    tailnet_diagnosis_text,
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
pub use self::skills::{InstalledSkill, SkillFilter, SkillTab};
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
pub use self::workspaces::linked_branch_name;
pub use self::workspaces::{
    ADD_REPO_ACTIONS, AddRepoField, AddRepoStep, AddRepoView, AgentMark, AgentMarkState,
    AlsoProject, BOARD_VISIBLE_ROWS, BoardRowView, BoardView, CLEANUP_IDLE_DAYS, CLEANUP_ROWS,
    CleanupFilter, CleanupOutcome, CleanupPhase, CleanupResult, CleanupRowView, CleanupView,
    CreateField, EvidenceTag, EvidenceTone, FieldView, GroupBy, HiddenKind, MAX_QUICK_COMMANDS,
    NavOverlay, NewTabAction, NewTabRow, NewTabRowKind, NewTabSubRow, NewWorkspaceView, PortView,
    QuickAction, QuickCommand, QuickField, QuickManageView, QuickScope, RowOverlap, SetupAction,
    SetupGuideView, SetupMilestone, SetupStepView, SidebarSection, SortBy, SourceTab, TabAction,
    TaskAction, TaskConfirmView, TaskGroupView, TaskMemberView, TaskNote, TaskRowView, ViewFilter,
    WORKSPACE_CARD_AGENT_H, WORKSPACE_CARD_GAP, WORKSPACE_CARD_REVIEW_H, WORKSPACE_CARD_SINGLE_H,
    WORKSPACE_GROUP_H, WORKSPACE_HEADER_H, WORKSPACE_NOTE_H, WORKSPACE_ROW_H, WorkspaceAgent,
    WorkspaceGroupView, WorkspaceLine, WorkspaceListView, WorkspacePr, WorkspaceRowView,
    WorkspaceSection, card_height, fetch_linked_item, hidden_kind_for, looks_like_git_url,
    parse_clone_progress, repo_name_from_url, row_height, row_two_line, set_hidden_kind,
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
pub use lumen_i18n::{DesktopOs, localize_keys};
pub use lumen_integrations::forge::{ForgeTask, TaskKind};
pub use lumen_integrations::links::attach::{LinkRefKind, LinkTab, WorkspaceLink, parse_reference};
pub use lumen_integrations::links::{LinkKind, LinkedItem};
pub use lumen_platform::os_ui::{
    machine_name_hint_id, privacy_card_ids, settings_page, sound_volume_supported, unread_badge_id,
};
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
pub use lumen_workspace::skills::{
    ContentReview, LoadMode, SkillEntry, SkillFreshness, SkillKind, SkillScope,
};
pub use lumen_workspace::{open_in, worktree_sources};

#[cfg(test)]
use std::cell::RefCell;
#[cfg(test)]
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(test)]
use std::time::Duration;
use std::time::Instant;

use lumen_provider::{ModelSpec, ProviderRegistry};

use lumen_core::dock::PRIMARY_GROUP;
use lumen_core::timeutil::now_secs;

use crate::groups::*;
use crate::model::NEW_SESSION_TITLE;
use crate::persist::PersistState;
use crate::sample::seed_sample_data;
use crate::types::FocusArea;
#[cfg(test)]
use crate::types::{ContextMenuState, ViewerState};
use lumen_common::host::home_dir;
use lumen_common::paths::tilde_display;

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

/// All application state, one sub-struct per concern (see [`groups`] and
/// `docs/architecture/state.md`).
pub struct State {
    /// The session list, the open one, usage totals, undo buffers and the sidebar search.
    pub(crate) chats: ChatList,
    /// The unsent message and everything that feeds it.
    pub(crate) composer: Composer,
    /// Provider, model, effort and mode, and what the providers report.
    pub(crate) models: ModelChoice,
    /// Running turns, approvals, checkpoints, spend and todos.
    pub(crate) chat: ChatRuntime,
    /// Presentation of the open transcript.
    pub(crate) transcript: Transcript,
    /// Window size, panes, tabs, focus, drags and list scroll offsets.
    pub(crate) layout: Layout,
    /// Pointer, hover, open menus and one-shot motion cues.
    pub(crate) frame: FrameState,
    /// Pickers, Quick Open and Jump, with their indexes and jobs.
    pub(crate) palette: Palette,
    /// The editor buffer, its preferences, LSP, DAP and diagnostics.
    pub(crate) code: CodeTools,
    /// The viewer, lightbox, browser panel and device screen.
    pub(crate) preview: Preview,
    /// Shown, split, parked and floating terminals.
    pub(crate) terms: Terminals,
    /// Agents: runs, CLI catalog, status, history and orchestration.
    pub(crate) fleet: Fleet,
    /// The open folder, the other workspaces and their lists.
    pub(crate) ws: WorkspaceState,
    /// File tree, file jobs, trash and workspace search.
    pub(crate) files: FileOps,
    /// Plugins and the trust prompts for hooks and MCP.
    pub(crate) ext: Extensions,
    /// Work that starts without a prompt: automations and bots.
    pub(crate) automation: AutomationState,
    /// Inbox, toasts, sounds, keep-awake and the pet.
    pub(crate) attention: Attention,
    /// App-wide settings, keys, updates, platform services and dialogs.
    pub(crate) app: AppShell,
    /// What the hosting process provides: data directory, clipboard, tasks and scene flags.
    pub(crate) host: Host,
    /// The status line; almost every concern writes it.
    pub(crate) status: StatusMessage,
    /// Where and how sessions are written.
    store: PersistState,
    /// Source control panel and diff views.
    scm: ScmState,
    /// Tasks page, pull/merge request page and checks panel.
    pub(crate) forge: forge_pages::ForgeUi,
    /// Full pages (Stats, Session history, Artifacts, Skills) and the accounts/profiles state.
    pub(crate) pages: pages::Pages,
    /// Fields each owner adds to the state (`<owner>_parts.rs`).
    #[allow(dead_code, reason = "read once an owner adds a field to its `Ext`")]
    pub(crate) parts: owner_state::OwnerStates,
}

/// A summary for diagnostics: `State` owns threads, channels and a PTY that have no useful `Debug`.
impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State")
            .field("sessions", &self.chats.sessions.len())
            .field("active", &self.chats.active)
            .field("busy", &self.busy())
            .field("status", &self.status)
            .field("cwd", &self.ws.cwd)
            .field("agents", &self.fleet.agents.len())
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
            state.app.settings_ui.watch_os();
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
        state.code.tools.lsp_auto = true;
        state.enable_nav_scans();
        state.arm_first_run_onboarding();
        state
    }

    /// Whether this process is the one that runs the data directory's background services.
    pub(crate) fn runs_background_services(&self) -> bool {
        self.automation.bots.runs_services()
    }

    /// Enable or disable external queues (CLI queue, companion approvals, and
    /// scheduled automations) while ticking this state. Headless one-shot CLI
    /// runs disable it so they never consume desktop work.
    pub fn set_external_polling(&mut self, enabled: bool) {
        self.host.external.enabled = enabled;
        // The daemon asks for this and may run connectors; a one-shot command gives it up.
        self.automation.bots.set_background(enabled);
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
            state.ws.cwd = workspace;
        }
        state.host.headless = headless;
        if !state.load() {
            state.seed_first_run(seed_data);
        }
        lumen_platform::logging::startup_mark("state_loaded");
        state.finish_startup();
        lumen_platform::logging::startup_mark("state_finished");
        state.sync_agent_tools();
        if !headless {
            // Snapshot and script runs of the app are tools: they start no connectors.
            state
                .automation
                .bots
                .set_background(!platform::launched_headless());
            state.apply_window_startup_requests();
            let cwd = state.ws.cwd.clone();
            state.ws.windows.register(&cwd);
        }
        state
    }

    /// Every field at its default, nothing read from disk but the provider registry.
    fn blank(data_dir: PathBuf) -> Self {
        // Read before the registry: an answer that arrives while it is built is looked at again.
        let login_env_seen = lumen_core::proc::login_env::generation();
        let providers = Arc::new(ProviderRegistry::discover_in(&data_dir));
        let bots = bots_ui::BotsUi::new(&data_dir);
        let persist_path = data_dir.join(lumen_core::paths::SESSIONS_FILE);
        let log_path = data_dir.join(lumen_core::paths::SESSIONS_LOG_FILE);
        Self {
            chats: ChatList::new(),
            composer: Composer::new(),
            models: ModelChoice::new(providers, login_env_seen),
            chat: ChatRuntime::new(&data_dir),
            transcript: Transcript::new(),
            layout: Layout::new(),
            frame: FrameState::new(),
            palette: Palette::new(),
            code: CodeTools::new(),
            preview: Preview::new(),
            terms: Terminals::new(&data_dir),
            fleet: Fleet::new(&data_dir),
            ws: WorkspaceState::new(&data_dir),
            files: FileOps::new(&data_dir),
            ext: Extensions::new(&data_dir),
            automation: AutomationState::new(bots),
            attention: Attention::new(&data_dir),
            app: AppShell::new(&data_dir),
            host: Host::new(&data_dir),
            status: StatusMessage::ready(),
            store: PersistState::new(persist_path, log_path),
            scm: ScmState::default(),
            forge: forge_pages::ForgeUi::default(),
            pages: pages::Pages::default(),
            parts: owner_state::OwnerStates::default(),
        }
    }

    /// First run (no stored sessions): one empty session, or the seeded data when asked for.
    fn seed_first_run(&mut self, seed_data: bool) {
        let sample_data = seed_data
            || lumen_common::proc::login_env::var("LUMEN_SEED_DATA")
                .is_ok_and(|value| sample_data_flag_enabled(Some(&value)));
        if sample_data {
            self.host.sample_data = true;
            self.models.provider = connections::FIXTURE_PROVIDER.into();
            self.models.model = connections::FIXTURE_MODEL.into();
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
        self.chats.sessions = sessions;
        self.chats.total_tokens = tokens;
        self.chats.total_cost = cost;
        self.chats.reset_serial();
        self.ensure_session_ids();
        self.save();
    }

    /// Repair what a crash left behind and load the sidecars (draft, extensions, viewer).
    fn finish_startup(&mut self) {
        self.ensure_session_ids();
        self.accounts_ensure_loaded_at();
        lumen_i18n::set_current(self.lang());
        self.relocalize_status();
        if !self.host.headless {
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
        if !self.host.headless {
            self.load_draft_sidecar();
            self.sync_open_tabs();
        }
        self.refresh_runtime_extensions();
        self.ensure_valid_model();
        settings::install_token_source(self.host.data_dir.clone());
        if !self.host.headless {
            self.refresh_model_catalog();
        }
        self.agent_status_startup();
        self.enforce_admin_policy();
        self.report_admin_policy();
        if !self.host.headless {
            if self.has_restore_seed() {
                self.files.tree.viewer_restore_path.clear();
                self.ws.restore_scroll = None;
                if let Some(path) = self.take_restore_next() {
                    self.open_file(&path);
                }
            } else if !self.files.tree.viewer_restore_path.is_empty() {
                let path = std::mem::take(&mut self.files.tree.viewer_restore_path);
                let scroll = self.ws.restore_scroll.take();
                self.open_file(&path);
                self.ws.restore_scroll = scroll;
            }
            self.refresh_files();
            self.refresh_notes();
        }
        if !self.host.headless {
            self.announce_pending_hooks();
            self.announce_pending_mcp();
        }
        for notice in self.host.take_notices() {
            self.push_system(notice);
        }
        self.join_held_turns(held);
        self.store.bench_seen = self.layout.bench.clone();
    }

    pub fn active_index(&self) -> usize {
        self.chats.active_index()
    }

    pub fn active_session(&self) -> Option<&Session> {
        self.chats.active_session()
    }

    pub(crate) fn active_session_mut(&mut self) -> Option<&mut Session> {
        self.chats.active_session_mut()
    }

    /// A session title as the interface shows it: the placeholder title of an empty session is
    /// stored in English and reads in the interface language.
    #[must_use]
    pub fn display_session_title(title: &str) -> String {
        if title == NEW_SESSION_TITLE {
            lumen_i18n::tr("shell.tabs.new_session")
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
        self.models
            .providers
            .find(&self.models.provider, &self.models.model)
    }

    pub fn provider_label(&self) -> String {
        self.selected_model()
            .map(|m| m.provider_label.clone())
            .unwrap_or_else(|| self.models.provider.clone())
    }

    pub fn model_label(&self) -> String {
        if let Some(label) = self.remote_model_label() {
            return label;
        }
        self.selected_model()
            .map(|m| m.label.clone())
            .unwrap_or_else(|| self.models.model.clone())
    }

    pub fn cwd_display(&self) -> String {
        tilde_display(&self.ws.cwd, home_dir().as_deref())
    }

    /// Display a path with a leading home directory shortened to `~`.
    pub fn tilde_path(&self, path: &str) -> String {
        tilde_display(Path::new(path), home_dir().as_deref())
    }

    pub(crate) fn home(&mut self) {
        let left = self.draft_key();
        self.chats.active = 0;
        self.follow_draft(&left);
        self.palette.picker = PickerKind::None;
        self.transcript.jump_to_end();
        self.set_focus(FocusArea::Chat);
        self.set_focused_group(PRIMARY_GROUP);
        self.save();
    }
}
