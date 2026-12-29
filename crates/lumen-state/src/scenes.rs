//! Deterministic scene builders used by the headless renderer.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use lumen_core::dock::{DockEdge, SplitAxis};
use lumen_core::tabs::TabKind;

use crate::State;
use crate::agents::{AgentRole, AgentRun, RunState};
use crate::approvals::{MAIN_TURN_OWNER, PendingApproval};
use crate::status::StatusMessage;
use crate::util::shorten;

/// Prompts of the recorded runs in the automation scenes.
pub(crate) const RUN_AUDIT_PROMPT: &str =
    "Audit dependency advisories and open a PR for safe updates.";
pub(crate) const RUN_RELEASE_PROMPT: &str = "Draft release notes from merged pull requests.";
pub(crate) const RUN_TRIAGE_PROMPT: &str = "Label new issues and route them to the right owner.";

impl State {
    /// `<slug>[:light][:ko]`: open one settings pane in the chosen theme and language.
    fn apply_pane_scene(&mut self, spec: &str) -> bool {
        let mut parts = spec.split(':');
        let Some(slug) = parts.next() else {
            return false;
        };
        let Some(pane) = crate::SettingsPane::ALL
            .iter()
            .copied()
            .find(|pane| pane.slug() == slug)
        else {
            return false;
        };
        let mut scroll: Option<f32> = None;
        for flag in parts {
            if let Some(value) = flag.strip_prefix("scroll=") {
                scroll = value.parse::<f32>().ok().filter(|value| value.is_finite());
                continue;
            }
            match flag {
                "light" => self.set_theme(false),
                "ko" => self.set_language(crate::Lang::Ko),
                _ => return false,
            }
        }
        self.show_settings_pane(pane);
        if let Some(y) = scroll {
            self.layout.settings_scroll = y.max(0.0);
        }
        true
    }
}

mod parts;

use std::ops::Range;
use std::sync::OnceLock;

/// Puts a `State` into one named scene.
pub type SceneBuilder = fn(&mut State);

/// The owners that may add scenes, in the order their tables follow the base table.
pub const SCENE_OWNERS: [&str; 12] = [
    "SidebarHome",
    "ChatAgents",
    "SettingsA",
    "SettingsB",
    "EditorFiles",
    "Git",
    "TerminalBrowser",
    "PlatformCli",
    "A11yI18n",
    "Pixel",
    "Motion",
    "Fixup",
];

/// The merged scene table and where each part starts.
struct SceneTable {
    all: Vec<(&'static str, SceneBuilder)>,
    /// `(owner, range into all)` for every owner, in [`SCENE_OWNERS`] order.
    owners: Vec<(&'static str, Range<usize>)>,
}

fn table() -> &'static SceneTable {
    static TABLE: OnceLock<SceneTable> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut all: Vec<(&'static str, SceneBuilder)> = BASE_SCENES.to_vec();
        let mut owners = Vec::new();
        for part in parts::OWNERS {
            let start = all.len();
            all.extend_from_slice(part.scenes);
            owners.push((part.owner, start..all.len()));
        }
        SceneTable { all, owners }
    })
}

/// Named scenes for `lumen --scene <name>`: deterministic states the headless renderer
/// snapshots. The frozen base table first, then every owner's table (`scenes/parts/<owner>.rs`).
pub fn scenes() -> &'static [(&'static str, SceneBuilder)] {
    &table().all
}

/// How many scenes the frozen base table holds; the scenes after them belong to owners.
pub fn base_scene_count() -> usize {
    BASE_SCENES.len()
}

/// The scenes one owner added (empty for an owner without any).
pub fn owner_scenes(owner: &str) -> &'static [(&'static str, SceneBuilder)] {
    table()
        .owners
        .iter()
        .find(|(name, _)| *name == owner)
        .and_then(|(_, range)| table().all.get(range.clone()))
        .unwrap_or_default()
}

/// The frozen base scenes. Do not add rows here: add them to `scenes/parts/<owner>.rs`.
const BASE_SCENES: &[(&str, SceneBuilder)] = &[
    ("home", |state| state.home()),
    ("chat-find", |state| {
        state.open_chat_find();
        state.handle_key(lumen_input::KeyInput::Text("stream".into()));
    }),
    ("slash-popup", |state| state.scene_slash_popup()),
    ("slash-popup-long", |state| state.scene_slash_popup_long()),
    ("light-slash-popup-long", |state| {
        state.set_theme(false);
        state.scene_slash_popup_long();
    }),
    ("slash-popup-mcp", |state| state.scene_slash_popup_mcp()),
    ("slash-popup-ko", |state| state.scene_slash_popup_ko()),
    ("light-slash-popup-ko", |state| {
        state.set_theme(false);
        state.scene_slash_popup_ko();
    }),
    ("slash-popup-few", |state| state.scene_slash_popup_few()),
    ("mention-popup-long", |state| {
        state.scene_mention_popup_long()
    }),
    ("light-mention-popup-long", |state| {
        state.set_theme(false);
        state.scene_mention_popup_long();
    }),
    ("mention-popup-ko", |state| state.scene_mention_popup_ko()),
    ("quick", |state| {
        state.open_quick_picker_query("provider");
        state.settle_background_jobs(Duration::from_secs(5));
    }),
    ("forge-tasks", |state| state.scene_forge_tasks()),
    ("forge-pr", |state| state.scene_forge_pr()),
    ("forge-pr-files", |state| state.scene_forge_pr_files()),
    ("light-forge-pr-files", |state| {
        state.set_theme(false);
        state.scene_forge_pr_files();
    }),
    ("forge-pr-files-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_forge_pr_files();
    }),
    ("forge-pr-conversation", |state| {
        state.scene_forge_pr_files();
        state.forge.pr.tab = crate::PrTab::Conversation;
    }),
    ("forge-checks", |state| {
        state.scene_forge_tasks();
        state.scene_forge_checks();
    }),
    ("light-forge-tasks", |state| {
        state.set_theme(false);
        state.scene_forge_tasks();
    }),
    ("ko-forge-tasks", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_forge_tasks();
    }),
    ("light-forge-pr", |state| {
        state.set_theme(false);
        state.scene_forge_pr();
    }),
    ("jump", |state| state.open_jump_picker()),
    ("settings", |state| state.show_settings()),
    // QA hook: `LUMEN_SCENE_PANE=<slug>[:light][:ko]` opens one settings pane.
    ("pane-env", |state| {
        let spec = lumen_common::proc::login_env::var("LUMEN_SCENE_PANE")
            .unwrap_or_else(|_| "editor:light".to_owned());
        state.apply_pane_scene(&spec);
    }),
    ("shortcuts", |state| {
        state.show_settings_pane(crate::SettingsPane::Shortcuts);
    }),
    ("shortcuts-recording", |state| {
        state.show_settings_pane(crate::SettingsPane::Shortcuts);
        state.scene_shortcut_recording();
    }),
    ("inbox", |state| state.open_inbox()),
    ("inbox-populated", |state| state.scene_inbox_items()),
    ("inbox-working", |state| {
        state.scene_chat_working();
        state.scene_inbox_items();
    }),
    ("stats", |state| state.scene_stats()),
    ("light-stats", |state| {
        state.set_theme(false);
        state.scene_stats();
    }),
    ("ko-stats", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_stats();
    }),
    ("history", |state| state.scene_history()),
    ("artifacts", |state| state.scene_artifacts()),
    ("skills", |state| state.scene_skills()),
    ("automations", |state| state.scene_automations()),
    ("light-automations", |state| {
        state.set_theme(false);
        state.scene_automations();
    }),
    ("automations-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_automations();
    }),
    ("automations-empty", |state| state.scene_automations_empty()),
    ("automations-runs", |state| state.scene_automations_runs()),
    ("automations-editor", |state| {
        state.scene_automations_editor()
    }),
    ("light-automations-editor", |state| {
        state.set_theme(false);
        state.scene_automations_editor();
    }),
    ("automations-editor-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_automations_editor();
    }),
    ("orchestration", |state| state.scene_orchestration_fixture()),
    ("light-orchestration", |state| {
        state.set_theme(false);
        state.scene_orchestration_fixture();
    }),
    ("orchestration-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_orchestration_fixture();
    }),
    ("settings-managed", |state| state.scene_settings_managed()),
    ("settings-orchestration", |state| {
        state.show_settings_anchor(crate::SettingsPane::Orchestration, "orchestration-depth");
    }),
    ("dashboard", |state| state.scene_dashboard()),
    ("light-dashboard", |state| {
        state.set_theme(false);
        state.scene_dashboard();
    }),
    ("dashboard-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_dashboard();
    }),
    ("settings-accounts", |state| state.scene_settings_accounts()),
    ("toasts", |state| state.scene_toasts()),
    ("light", |state| state.set_theme(false)),
    ("settings-search", |state| {
        state.show_settings();
        state.settings_focus_field(crate::SettingsField::Search);
        state.settings_set_query("mo");
    }),
    ("settings-agent", |state| {
        state.scene_dictation_fixture();
        state.show_settings_pane(crate::SettingsPane::Agent);
    }),
    ("settings-dictation", |state| {
        state.scene_dictation_fixture();
        state.show_settings_anchor(crate::SettingsPane::Voice, "dictation-status");
    }),
    // A fresh scene home never consented, so the switch opens the dialog and writes nothing.
    ("hook-consent", |state| {
        state.agent_status_toggle_hooks(true)
    }),
    ("settings-remote", |state| state.scene_settings_remote()),
    ("settings-remote-add", |state| {
        state.scene_settings_remote();
        state.settings_remote_focus_add();
    }),
    ("light-settings-remote-add", |state| {
        state.set_theme(false);
        state.scene_settings_remote();
        state.settings_remote_focus_add();
    }),
    ("ko-settings-remote-add", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_settings_remote();
        state.settings_remote_focus_add();
    }),
    ("light-settings-remote", |state| {
        state.set_theme(false);
        state.scene_settings_remote();
    }),
    ("settings-experimental", |state| {
        state.show_settings_anchor(crate::SettingsPane::Advanced, "flag-pet");
    }),
    ("settings-pass", |state| state.scene_settings_pass()),
    ("dictation", |state| state.scene_dictation_recording()),
    ("settings-appearance", |state| {
        state.show_settings_pane(crate::SettingsPane::Appearance);
    }),
    ("settings-select", |state| {
        // The language row now lives in Appearance: scroll to it so the list opens under a
        // trigger that is on screen.
        state.store.clock.freeze();
        state.show_settings_anchor(crate::SettingsPane::Appearance, "language");
        state.settings_toggle_select("language");
    }),
    ("light-settings-select", |state| {
        state.set_theme(false);
        state.show_settings_pane(crate::SettingsPane::Appearance);
        state.settings_toggle_select("theme-dark-slot");
    }),
    ("settings-folder", |state| {
        state.show_settings_pane(crate::SettingsPane::General);
        state.settings_open_sub(crate::SettingsSub::WorkspaceFolder);
    }),
    ("settings-worktrees", |state| {
        state.show_settings_pane(crate::SettingsPane::General);
        state.settings_open_sub(crate::SettingsSub::Worktrees);
    }),
    ("settings-open-in", |state| {
        state.show_settings_pane(crate::SettingsPane::General);
        state.settings_open_sub(crate::SettingsSub::OpenIn);
        state.scene_detect_every_app();
    }),
    ("settings-editor-diffs", |state| {
        state.show_settings_pane(crate::SettingsPane::General);
        state.settings_open_sub(crate::SettingsSub::EditorDiffs);
    }),
    ("settings-editor", |state| {
        state.show_settings_pane(crate::SettingsPane::Editor);
    }),
    ("settings-terminal", |state| {
        state.show_settings_pane(crate::SettingsPane::Terminal);
    }),
    ("settings-notifications", |state| {
        state.show_settings_pane(crate::SettingsPane::Notifications);
    }),
    ("settings-mcp", |state| state.scene_settings_mcp()),
    ("settings-mobile", |state| {
        state.show_settings_pane(crate::SettingsPane::Mobile);
    }),
    ("settings-privacy", |state| state.scene_settings_privacy()),
    ("mobile-page", |state| state.open_mobile_page()),
    ("light-mobile-page", |state| {
        state.set_theme(false);
        state.open_mobile_page();
    }),
    ("settings-git", |state| {
        state.show_settings_pane(crate::SettingsPane::Git);
    }),
    ("light-settings-git", |state| {
        state.set_theme(false);
        state.show_settings_pane(crate::SettingsPane::Git);
    }),
    ("settings-integrations", |state| {
        state.scene_settings_integrations()
    }),
    ("light-settings-integrations", |state| {
        state.set_theme(false);
        state.scene_settings_integrations();
    }),
    ("settings-integrations-open", |state| {
        state.scene_settings_integrations_open();
    }),
    ("ko-settings-integrations-open", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_settings_integrations_open();
    }),
    ("ko-settings-integrations", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_settings_integrations();
    }),
    ("settings-tasks", |state| {
        // Seeded first, so entering the pane does not probe the machine's own `gh` and `glab`.
        state.scene_settings_integrations();
        state.show_settings_anchor(crate::SettingsPane::Integrations, "tasks-source");
    }),
    ("settings-quick-commands", |state| {
        state.show_settings_anchor(crate::SettingsPane::Terminal, "quick-list");
    }),
    ("settings-browser", |state| {
        state.show_settings_pane(crate::SettingsPane::Browser);
    }),
    ("settings-artifacts", |state| {
        state.show_settings_anchor(crate::SettingsPane::Sharing, "artifacts-open");
    }),
    ("light-settings-artifacts", |state| {
        state.set_theme(false);
        state.show_settings_anchor(crate::SettingsPane::Sharing, "artifacts-open");
    }),
    ("settings-skills", |state| {
        state.show_settings_anchor(crate::SettingsPane::Sharing, "share-allow");
    }),
    ("light-skills", |state| {
        state.set_theme(false);
        state.scene_skills();
    }),
    ("ko-skills", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_skills();
    }),
    ("settings-sharing", |state| {
        state.show_settings_anchor(crate::SettingsPane::Sharing, "share-publish");
    }),
    ("light-settings-sharing", |state| {
        state.set_theme(false);
        state.show_settings_anchor(crate::SettingsPane::Sharing, "share-publish");
    }),
    ("ko-settings-sharing", |state| {
        state.set_language(crate::Lang::Ko);
        state.show_settings_anchor(crate::SettingsPane::Sharing, "share-publish");
    }),
    // --- Bots scenes ---
    ("settings-bots", |state| state.scene_bots("list")),
    ("settings-bot-page", |state| state.scene_bots("page")),
    ("settings-bot-who", |state| state.scene_bots("who")),
    ("settings-bot-members", |state| state.scene_bots("members")),
    ("settings-bot-item", |state| state.scene_bots("item")),
    ("light-settings-bot-page", |state| {
        state.set_theme(false);
        state.scene_bots("page");
    }),
    ("dialog-bot-templates", |state| {
        state.scene_bots("templates")
    }),
    ("sidebar-bots", |state| state.scene_bots("sidebar")),
    ("light-settings-bots", |state| {
        state.set_theme(false);
        state.scene_bots("list");
    }),
    ("light-dialog-bot-templates", |state| {
        state.set_theme(false);
        state.scene_bots("templates");
    }),
    ("ko-settings-general", |state| {
        state.set_language(crate::Lang::Ko);
        state.show_settings_pane(crate::SettingsPane::General);
    }),
    ("ko-settings-appearance", |state| {
        state.set_language(crate::Lang::Ko);
        state.show_settings_pane(crate::SettingsPane::Appearance);
    }),
    ("ko-settings-editor", |state| {
        state.set_language(crate::Lang::Ko);
        state.show_settings_pane(crate::SettingsPane::Editor);
    }),
    ("ko-settings-git", |state| {
        state.set_language(crate::Lang::Ko);
        state.show_settings_pane(crate::SettingsPane::Git);
    }),
    ("ko-settings-usage", |state| {
        state.set_language(crate::Lang::Ko);
        state.show_settings_pane(crate::SettingsPane::Usage);
    }),
    ("ko-settings-remote", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_settings_remote();
    }),
    ("ko-settings-quick-commands", |state| {
        state.set_language(crate::Lang::Ko);
        state.show_settings_anchor(crate::SettingsPane::Terminal, "quick-list");
    }),
    ("ko-settings-artifacts", |state| {
        state.set_language(crate::Lang::Ko);
        state.show_settings_anchor(crate::SettingsPane::Sharing, "artifacts-open");
    }),
    ("ko-settings-bots", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_bots("list");
    }),
    ("ko-dialog-bot-templates", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_bots("templates");
    }),
    // --- Settings panes A scenes ---
    ("settings-plugins", |state| {
        state.show_settings_pane(crate::SettingsPane::Plugins);
    }),
    ("light-settings-terminal", |state| {
        state.set_theme(false);
        state.show_settings_pane(crate::SettingsPane::Terminal);
    }),
    ("light-settings-browser", |state| {
        state.set_theme(false);
        state.show_settings_pane(crate::SettingsPane::Browser);
    }),
    ("light-settings-mobile", |state| {
        state.set_theme(false);
        state.show_settings_pane(crate::SettingsPane::Mobile);
    }),
    ("light-settings-mcp", |state| {
        state.set_theme(false);
        state.scene_settings_mcp();
    }),
    ("light-settings-tasks", |state| {
        state.set_theme(false);
        // Seeded first, so entering the pane does not probe the machine's own `gh` and `glab`.
        state.scene_settings_integrations();
        state.show_settings_anchor(crate::SettingsPane::Integrations, "tasks-source");
    }),
    ("light-settings-skills", |state| {
        state.set_theme(false);
        state.show_settings_anchor(crate::SettingsPane::Sharing, "share-allow");
    }),
    ("light-settings-plugins", |state| {
        state.set_theme(false);
        state.show_settings_pane(crate::SettingsPane::Plugins);
    }),
    ("ko-settings-terminal", |state| {
        state.set_language(crate::Lang::Ko);
        state.show_settings_pane(crate::SettingsPane::Terminal);
    }),
    ("ko-settings-browser", |state| {
        state.set_language(crate::Lang::Ko);
        state.show_settings_pane(crate::SettingsPane::Browser);
    }),
    ("ko-settings-mobile", |state| {
        state.set_language(crate::Lang::Ko);
        state.show_settings_pane(crate::SettingsPane::Mobile);
    }),
    ("ko-settings-tasks", |state| {
        state.set_language(crate::Lang::Ko);
        // Seeded first, so entering the pane does not probe the machine's own `gh` and `glab`.
        state.scene_settings_integrations();
        state.show_settings_anchor(crate::SettingsPane::Integrations, "tasks-source");
    }),
    ("ko-settings-skills", |state| {
        state.set_language(crate::Lang::Ko);
        state.show_settings_anchor(crate::SettingsPane::Sharing, "share-allow");
    }),
    ("ko-settings-plugins", |state| {
        state.set_language(crate::Lang::Ko);
        state.show_settings_pane(crate::SettingsPane::Plugins);
    }),
    ("settings-repository", |state| {
        state.seed_repository_projects();
        state.show_settings_pane(crate::SettingsPane::Repository);
    }),
    ("light-settings-repository", |state| {
        state.set_theme(false);
        state.seed_repository_projects();
        state.show_settings_pane(crate::SettingsPane::Repository);
    }),
    ("ko-settings-repository", |state| {
        state.set_language(crate::Lang::Ko);
        state.seed_repository_projects();
        state.show_settings_pane(crate::SettingsPane::Repository);
    }),
    ("settings-automations", |state| {
        state.show_settings_anchor(crate::SettingsPane::Agent, "automations");
    }),
    ("settings-projects", |state| {
        state.show_settings_pane(crate::SettingsPane::Projects);
    }),
    ("settings-advanced", |state| {
        state.show_settings_pane(crate::SettingsPane::Advanced);
    }),
    ("settings-usage", |state| {
        state.show_settings_pane(crate::SettingsPane::Usage);
    }),
    ("light-settings-usage", |state| {
        state.set_theme(false);
        state.show_settings_pane(crate::SettingsPane::Usage);
    }),
    ("settings-korean", |state| {
        state.set_language(crate::Lang::Ko);
        state.show_settings();
    }),
    ("settings-narrow-nav", |state| {
        state.show_settings();
        state.settings_toggle_nav();
    }),
    ("light-settings", |state| {
        state.set_theme(false);
        state.show_settings();
    }),
    ("split", |state| state.toggle_split_terminal()),
    ("terminal-empty", |state| state.scene_terminal_empty()),
    ("terminal-floating", |state| state.scene_floating_terminal()),
    ("light-terminal-floating", |state| {
        state.set_theme(false);
        state.scene_floating_terminal();
    }),
    ("terminal-quick-menu", |state| {
        state.scene_terminal_quick_menu()
    }),
    ("light-terminal-quick-menu", |state| {
        state.set_theme(false);
        state.scene_terminal_quick_menu();
    }),
    ("light-quick-menu", |state| {
        state.set_theme(false);
        state.scene_quick_menu();
    }),
    ("light-terminal-empty", |state| {
        state.set_theme(false);
        state.scene_terminal_empty();
    }),
    ("nested", |state| state.scene_nested_split()),
    ("nested-light", |state| {
        state.set_theme(false);
        state.scene_nested_split();
    }),
    ("approval", |state| state.scene_approval()),
    ("approval-diff", |state| state.scene_approval_diff()),
    ("approval-full", |state| state.scene_approval_full()),
    ("approval-binary", |state| {
        state.scene_approval_unseen(false)
    }),
    ("approval-oversize", |state| {
        state.scene_approval_unseen(true)
    }),
    ("approval-large", |state| state.scene_approval_large(false)),
    ("approval-large-read", |state| {
        state.scene_approval_large(true);
    }),
    ("attention-long", |state| state.scene_attention_long()),
    ("attention", |state| state.scene_attention()),
    ("light-attention", |state| {
        state.set_theme(false);
        state.scene_attention();
    }),
    ("worker", |state| state.scene_worker_sheet()),
    ("context", |state| state.scene_context_menu()),
    ("context-panel", |state| state.scene_context_panel()),
    ("scm", |state| state.scene_scm_panel()),
    ("scm-light", |state| {
        state.set_theme(false);
        state.scene_scm_panel();
    }),
    ("scm-live", |state| state.scene_scm_live(false)),
    ("scm-live-diff", |state| state.scene_scm_live(true)),
    ("scm-menu", |state| state.scene_scm_menu()),
    ("scm-turn", |state| state.scene_scm_turn()),
    ("chat-working", |state| state.scene_chat_working()),
    ("scm-base", |state| state.scene_scm_base_picker()),
    ("scm-confirm", |state| state.scene_scm_confirm()),
    ("scm-tree", |state| state.scene_scm_tree()),
    ("scm-wrap", |state| state.scene_scm_wrap()),
    ("scm-full", |state| state.scene_scm_full()),
    ("scm-conflict", |state| state.scene_scm_conflict()),
    ("scm-diff-split", |state| {
        state.scene_scm_diff(
            crate::DiffLayout::Split,
            true,
            false,
            crate::DiffSource::Unstaged,
        );
    }),
    ("scm-diff-inline", |state| {
        state.scene_scm_diff(
            crate::DiffLayout::Inline,
            false,
            false,
            crate::DiffSource::Unstaged,
        );
    }),
    ("scm-diff-note", |state| {
        state.scene_scm_diff(
            crate::DiffLayout::Split,
            true,
            true,
            crate::DiffSource::Unstaged,
        );
    }),
    ("scm-diff-staged", |state| {
        state.scene_scm_diff(
            crate::DiffLayout::Split,
            true,
            false,
            crate::DiffSource::Staged,
        );
    }),
    ("workspaces", |state| state.scene_workspaces()),
    ("workspaces-light", |state| {
        state.set_theme(false);
        state.scene_workspaces();
    }),
    ("new-workspace", |state| state.scene_new_workspace()),
    ("new-workspace-filled", |state| {
        state.scene_new_workspace_filled();
    }),
    ("ko-new-workspace", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_new_workspace();
    }),
    ("new-task", |state| state.scene_new_task()),
    ("ko-new-task", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_new_task();
    }),
    ("task-group", |state| state.scene_task_group()),
    ("ko-task-group", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_task_group();
    }),
    ("workspace-board", |state| state.scene_workspace_board()),
    ("cleanup", |state| state.scene_cleanup()),
    ("add-repo", |state| state.scene_add_repo()),
    ("add-repo-clone", |state| state.scene_add_repo_clone()),
    ("setup-guide", |state| state.scene_setup_guide()),
    ("cleanup-confirm", |state| state.scene_cleanup_confirm()),
    ("quick-commands", |state| state.scene_quick_manage()),
    ("quick-menu", |state| state.scene_quick_menu()),
    ("ports", |state| state.scene_ports()),
    ("status-segments", |state| state.scene_status_segments()),
    ("pet", |state| state.scene_pet()),
    ("ws-menu", |state| state.scene_ws_menu()),
    ("blame-commit", |state| state.scene_blame_commit()),
    ("tab-drag", |state| state.scene_tab_drag()),
    ("search", |state| state.scene_search()),
    ("search-structural", |state| state.scene_search_structural()),
    ("search-structural-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_search_structural();
    }),
    ("onboarding", |state| state.open_onboarding()),
    ("onboarding-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.open_onboarding();
    }),
    ("notes", |state| state.show_notes()),
    ("notes-split", |state| {
        // The fixture note lives under the data directory: a scene never writes into the
        // checkout it happens to run in.
        let root = state.host.data_dir.join("workspace");
        if std::fs::create_dir_all(&root).is_ok() {
            state.set_workspace(&root);
        }
        let dir = state.notes_dir();
        let inside =
            lumen_common::paths::canonicalize(&root).is_ok_and(|root| dir.starts_with(root));
        if inside && std::fs::create_dir_all(&dir).is_ok() {
            // A note that cannot be written leaves the scene on the home screen, which the
            // distinct-scenes test reports.
            let _ = std::fs::write(dir.join("plan.md"), "# Plan\n\n- [ ] Ship the release\n");
        }
        // Which language servers a machine has installed, and how far the file tree scan got,
        // must not show in the frame.
        state.code.tools.lsp_disabled = true;
        if state.open_note("plan.md") {
            for _ in 0..200 {
                state.tick();
                if state.code.edit_mode {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        // Opening the note shows its file in the tree; the scene is about the editor.
        state.layout.inspector_open = false;
    }),
    ("about", |state| {
        state.show_settings_pane(crate::SettingsPane::About)
    }),
    ("light-inbox", |state| {
        state.set_theme(false);
        state.scene_inbox_items();
    }),
    ("ko-inbox", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_inbox_items();
    }),
    ("light-toasts", |state| {
        state.set_theme(false);
        state.scene_toasts();
    }),
    ("light-quick", |state| {
        state.set_theme(false);
        state.open_quick_picker_query("provider");
        state.settle_background_jobs(Duration::from_secs(5));
    }),
    ("light-viewer", |state| {
        state.set_theme(false);
        state.open_file("crates/framework/src/lib.rs");
        for _ in 0..200 {
            state.tick();
            if state.preview.viewer.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }),
    ("light-shortcuts", |state| {
        state.set_theme(false);
        state.show_settings_pane(crate::SettingsPane::Shortcuts);
    }),
    ("light-settings-search", |state| {
        state.set_theme(false);
        state.show_settings();
        state.settings_focus_field(crate::SettingsField::Search);
        state.settings_set_query("mo");
    }),
    ("light-settings-agent", |state| {
        state.set_theme(false);
        state.scene_dictation_fixture();
        state.show_settings_pane(crate::SettingsPane::Agent);
    }),
    ("light-settings-dictation", |state| {
        state.set_theme(false);
        state.scene_dictation_fixture();
        state.show_settings_pane(crate::SettingsPane::Agent);
    }),
    ("light-settings-mcp", |state| {
        state.set_theme(false);
        state.scene_settings_mcp();
    }),
    ("light-settings-mobile", |state| {
        state.set_theme(false);
        state.show_settings_pane(crate::SettingsPane::Mobile);
    }),
    ("light-settings-privacy", |state| {
        state.set_theme(false);
        state.scene_settings_privacy();
    }),
    ("light-settings-korean", |state| {
        state.set_theme(false);
        state.set_language(crate::Lang::Ko);
        state.show_settings();
    }),
    ("light-worker", |state| {
        state.set_theme(false);
        state.scene_worker_sheet();
    }),
    ("light-context", |state| {
        state.set_theme(false);
        state.scene_context_menu();
    }),
    ("light-approval", |state| {
        state.set_theme(false);
        state.scene_approval();
    }),
    ("light-scm-menu", |state| {
        state.set_theme(false);
        state.scene_scm_menu();
    }),
    ("light-scm-confirm", |state| {
        state.set_theme(false);
        state.scene_scm_confirm();
    }),
    ("light-scm-diff-split", |state| {
        state.set_theme(false);
        state.scene_scm_diff(
            crate::DiffLayout::Split,
            true,
            false,
            crate::DiffSource::Unstaged,
        );
    }),
    ("light-new-workspace", |state| {
        state.set_theme(false);
        state.scene_new_workspace();
    }),
    ("light-workspace-board", |state| {
        state.set_theme(false);
        state.scene_workspace_board();
    }),
    ("light-cleanup", |state| {
        state.set_theme(false);
        state.scene_cleanup();
    }),
    ("light-cleanup-confirm", |state| {
        state.set_theme(false);
        state.scene_cleanup_confirm();
    }),
    ("light-quick-commands", |state| {
        state.set_theme(false);
        state.scene_quick_manage();
    }),
    ("light-ports", |state| {
        state.set_theme(false);
        state.scene_ports();
    }),
    ("light-search", |state| {
        state.set_theme(false);
        state.scene_search();
    }),
    ("light-onboarding", |state| {
        state.set_theme(false);
        state.open_onboarding();
    }),
    ("light-notes", |state| {
        state.set_theme(false);
        state.show_notes();
    }),
    ("light-about", |state| {
        state.set_theme(false);
        state.show_settings_pane(crate::SettingsPane::About);
    }),
    ("app-menu", |state| {
        state.toggle_app_menu_title(crate::AppMenuId::File);
    }),
    ("app-menu-recent", |state| {
        state.scene_app_menu_recent();
    }),
    ("about-dialog", |state| {
        state.open_about_dialog();
    }),
    // Window translucency: the chrome carries alpha and the snapshot keeps it (PNG with alpha).
    ("glass", |state| {
        state.set_window_translucency(true);
        state.home();
    }),
    ("glass-light", |state| {
        state.set_theme(false);
        state.set_window_translucency(true);
        state.home();
    }),
    // Menu bar placement and translucency rows.
    ("settings-menu-bar", |state| {
        state.set_menu_bar_mode(crate::MenuBarMode::InWindow);
        state.show_settings_anchor(crate::SettingsPane::General, "menu-bar");
    }),
    ("settings-translucency", |state| {
        state.show_settings_pane(crate::SettingsPane::Appearance);
        state.set_window_translucency(true);
    }),
    ("workspaces-search-empty", |state| {
        state.scene_workspaces();
        state.start_search();
        state.handle_key(lumen_input::KeyInput::Text("zzzz-no-match".into()));
    }),
    ("light-workspaces-search-empty", |state| {
        state.set_theme(false);
        state.scene_workspaces();
        state.start_search();
        state.handle_key(lumen_input::KeyInput::Text("zzzz-no-match".into()));
    }),
    ("sidebar-search-hover", |state| {
        state.scene_workspaces();
        state.handle_pointer_move(120.0, 92.0);
        state.set_hover(Some("nav.search".into()));
    }),
    ("workspaces-search-empty-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_workspaces();
        state.start_search();
        state.handle_key(lumen_input::KeyInput::Text("zzzz-no-match".into()));
    }),
    // ---- git depth scenes (history, commit, stashes, branches, bulk, recovery, PR) ----
    ("scm-history", |state| state.scene_scm_history()),
    ("scm-scope-menu", |state| state.scene_scm_scope_menu()),
    ("scm-scope-commit", |state| state.scene_scm_scope_commit()),
    ("scm-scope-range", |state| state.scene_scm_scope_range()),
    ("light-scm-scope-menu", |state| {
        state.set_theme(false);
        state.scene_scm_scope_menu();
    }),
    ("scm-scope-menu-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_scm_scope_menu();
    }),
    ("scm-commit", |state| state.scene_scm_commit()),
    ("scm-stashes", |state| state.scene_scm_stashes()),
    ("scm-branches", |state| state.scene_scm_branches()),
    ("scm-branches-confirm", |state| {
        state.scene_scm_branches_confirm()
    }),
    ("scm-bulk", |state| state.scene_scm_bulk()),
    ("scm-recovery", |state| state.scene_scm_recovery()),
    ("scm-operation", |state| state.scene_scm_operation()),
    ("scm-pr", |state| state.scene_scm_pr()),
    ("scm-pr-done", |state| state.scene_scm_pr_done()),
    ("light-scm-history", |state| {
        state.set_theme(false);
        state.scene_scm_history();
    }),
    ("light-scm-pr", |state| {
        state.set_theme(false);
        state.scene_scm_pr();
    }),
    // ---- end git depth scenes ----
    // Product dialogs: shortcut sheet, what's new, update, trust, confirmations, export,
    // notification setup and large paste.
    ("shortcuts-sheet", |state| state.scene_shortcuts_sheet()),
    ("whats-new", |state| state.scene_whats_new()),
    ("update-dialog", |state| state.scene_update_dialog()),
    // ---- platform services scenes ----
    ("update-ready", |state| state.scene_update_ready()),
    ("update-downloading", |state| {
        state.scene_update_downloading()
    }),
    ("update-pill", |state| {
        state.scene_update_pill();
        // Shut the dialog without dismissing the version: dismissing also hides the pill.
        state.app.overlay_dialogs.update.open = false;
    }),
    ("telemetry-consent", |state| state.scene_telemetry_consent()),
    ("telemetry-log", |state| state.scene_telemetry_log()),
    ("crash-dialog", |state| state.scene_crash_dialog()),
    // ---- end platform services scenes ----
    ("trust-dialog", |state| state.scene_trust_dialog()),
    ("confirm-delete", |state| state.scene_confirm_delete()),
    ("edit-details", |state| state.scene_edit_details()),
    ("edit-details-links", |state| {
        state.scene_edit_details_links()
    }),
    ("light-edit-details", |state| {
        state.set_theme(false);
        state.scene_edit_details();
    }),
    ("ko-edit-details-links", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_edit_details_links();
    }),
    ("confirm-delete-workspace", |state| {
        state.scene_confirm_delete_workspace();
    }),
    ("confirm-rename", |state| state.scene_confirm_rename()),
    ("export-dialog", |state| state.scene_export_dialog()),
    ("notification-setup", |state| {
        state.scene_notification_setup()
    }),
    ("large-paste", |state| state.scene_large_paste()),
    ("light-shortcuts-sheet", |state| {
        state.set_theme(false);
        state.scene_shortcuts_sheet();
    }),
    ("chat-empty", |state| state.scene_chat_empty()),
    ("chat-rich", |state| state.scene_chat_rich()),
    ("chat-md", |state| state.scene_chat_md()),
    ("chat-rollup", |state| state.scene_chat_rollup()),
    ("chat-busy", |state| state.scene_chat_busy()),
    ("chat-model-popover", |state| {
        state.scene_chat_empty();
        state.set_picker(crate::PickerKind::Models);
    }),
    ("light-chat-model-popover", |state| {
        state.set_theme(false);
        state.scene_chat_empty();
        state.set_picker(crate::PickerKind::Models);
    }),
    ("chat-mode-popover", |state| {
        state.scene_chat_empty();
        state.set_picker(crate::PickerKind::Modes);
    }),
    ("chat-chips", |state| {
        state.scene_chat_empty();
        state.set_plan_mode(true);
        state.set_goal("Ship the retry fix");
    }),
    ("chat-busy-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_chat_busy();
    }),
    ("chat-approval-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_approval_full();
    }),
    ("chat-busy-light", |state| {
        state.set_theme(false);
        state.scene_chat_busy();
    }),
    ("viewer", |state| {
        state.open_file("crates/framework/src/lib.rs");
        for _ in 0..200 {
            state.tick();
            if state.preview.viewer.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }),
    ("viewer-large", |state| state.scene_viewer_large()),
    ("viewer-edit", |state| {
        state.open_file("crates/framework/src/lib.rs");
        for _ in 0..200 {
            state.tick();
            if state.preview.viewer.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        state.enter_edit_mode();
    }),
    ("editor-folds", |state| {
        state.set_vim_mode(true);
        state.open_file("crates/framework/src/lib.rs");
        for _ in 0..200 {
            state.tick();
            if state.preview.viewer.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        state.enter_edit_mode();
        for ch in ":1,5fold".chars() {
            state.handle_key(lumen_input::KeyInput::Text(ch.to_string()));
        }
        state.handle_key(lumen_input::KeyInput::Enter);
    }),
    ("editor-tabs", |state| state.scene_editor_tabs()),
    ("editor-tabs-pinned", |state| {
        state.scene_editor_tabs_pinned()
    }),
    ("light-editor-tabs-pinned", |state| {
        state.set_theme(false);
        state.scene_editor_tabs_pinned();
    }),
    ("editor-tabs-switcher", |state| {
        state.scene_editor_tabs_switcher()
    }),
    ("light-editor-tabs-switcher", |state| {
        state.set_theme(false);
        state.scene_editor_tabs_switcher();
    }),
    ("editor-split", |state| state.scene_editor_split()),
    ("editor-symbols", |state| state.scene_editor_symbols()),
    ("editor-table", |state| state.scene_editor_table()),
    ("editor-jpeg", |state| state.scene_editor_jpeg()),
    ("editor-webp", |state| state.scene_editor_webp()),
    ("viewer-image-anim", |state| state.scene_viewer_image_anim()),
    ("viewer-image-apng", |state| state.scene_viewer_image_apng()),
    ("editor-sticky", |state| state.scene_editor_sticky()),
    ("editor-find-cursors", |state| {
        state.scene_editor_find_cursors()
    }),
    ("editor-box", |state| state.scene_editor_box()),
    ("viewer-preview", |state| state.scene_viewer_preview()),
    ("light-viewer-preview", |state| {
        state.set_theme(false);
        state.scene_viewer_preview();
    }),
    ("agents", |state| state.scene_multi_agent()),
    ("browser-live", |state| state.scene_browser_live()),
    ("browser-error", |state| state.scene_browser_error()),
    ("browser-history", |state| state.scene_browser_history()),
    ("browser-newtab", |state| state.scene_browser_new_tab()),
    ("light-browser-error", |state| {
        state.set_theme(false);
        state.scene_browser_error();
    }),
    ("new-tab-menu", |state| state.scene_new_tab_menu()),
    ("sidebar-collapsed", |state| state.scene_sidebar_collapsed()),
    ("usage-popover", |state| state.scene_usage_popover()),
    ("sidebar-light", |state| {
        state.set_theme(false);
        state.scene_workspaces();
    }),
    ("sidebar-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_workspaces();
    }),
    ("centre-tabs", |state| state.scene_centre_tabs()),
    ("light-centre-tabs", |state| {
        state.set_theme(false);
        state.scene_centre_tabs();
    }),
    ("centre-tabs-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_centre_tabs();
    }),
    ("centre-markdown", |state| state.scene_centre_markdown()),
    ("centre-diff", |state| {
        state.scene_scm_diff(
            crate::DiffLayout::Inline,
            false,
            false,
            crate::DiffSource::Unstaged,
        );
    }),
    ("viewer-side-panel", |state| state.scene_viewer_side_panel()),
    ("settings-computer-use", |state| {
        state.set_computer_use(true);
        state.show_settings_anchor(crate::SettingsPane::Browser, "computer-use");
    }),
    ("light-settings-computer-use", |state| {
        state.set_theme(false);
        state.set_computer_use(true);
        state.show_settings_anchor(crate::SettingsPane::Browser, "computer-use");
    }),
    ("ko-settings-computer-use", |state| {
        state.set_language(crate::Lang::Ko);
        state.set_computer_use(true);
        state.show_settings_anchor(crate::SettingsPane::Browser, "computer-use");
    }),
    // Agent backends: question card, plan review and an approval with "always allow".
    ("agent-question", |state| state.scene_agent_question()),
    ("agent-plan", |state| state.scene_agent_plan()),
    ("agent-always", |state| state.scene_agent_always()),
    ("agent-context", |state| state.scene_agent_context()),
    ("agent-reply-typed", |state| state.scene_agent_reply_typed()),
    ("agent-plan-typed", |state| state.scene_agent_plan_typed()),
    ("agent-secret", |state| state.scene_agent_secret()),
    ("agent-step", |state| state.scene_agent_step()),
    ("agent-secret-command", |state| {
        state.scene_agent_secret_command();
    }),
    ("agent-secret-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_agent_secret();
    }),
    ("agent-step-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_agent_step();
    }),
    ("agent-secret-command-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_agent_secret_command();
    }),
    ("light-agent-secret", |state| {
        state.set_theme(false);
        state.scene_agent_secret();
    }),
    ("light-agent-question", |state| {
        state.set_theme(false);
        state.scene_agent_question();
    }),
    ("light-agent-plan", |state| {
        state.set_theme(false);
        state.scene_agent_plan();
    }),
    ("agent-question-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_agent_question();
    }),
    // --- Plugins (format 2) ---
    ("plugin-detail", |state| state.scene_plugin_detail()),
    ("plugin-consent", |state| state.scene_plugin_consent()),
    ("plugin-page", |state| state.scene_plugin_page()),
    ("ko-plugin-detail", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_plugin_detail();
    }),
    ("ko-plugin-consent", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_plugin_consent();
    }),
    ("light-plugin-page", |state| {
        state.set_theme(false);
        state.scene_plugin_page();
    }),
    ("ko-plugin-page", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_plugin_page();
    }),
    ("plugin-gallery", |state| state.scene_plugin_gallery()),
    ("viewer-notebook", |state| state.scene_viewer_notebook()),
    ("ko-viewer-notebook", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_viewer_notebook();
    }),
    ("light-viewer-notebook", |state| {
        state.set_theme(false);
        state.scene_viewer_notebook();
    }),
    ("mobile-emulator", |state| state.scene_emulator_screen()),
    ("ko-mobile-emulator", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_emulator_screen();
    }),
    ("light-mobile-emulator", |state| {
        state.set_theme(false);
        state.scene_emulator_screen();
    }),
    ("ko-plugin-gallery", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_plugin_gallery();
    }),
    ("viewer-pdf", |state| state.scene_viewer_pdf(true, true)),
    ("viewer-pdf-plain", |state| {
        state.scene_viewer_pdf(true, false)
    }),
    ("viewer-pdf-no-renderer", |state| {
        state.scene_viewer_pdf(false, false);
    }),
    ("light-viewer-pdf", |state| {
        state.set_theme(false);
        state.scene_viewer_pdf(true, true);
    }),
    ("viewer-media-audio", |state| {
        state.scene_viewer_media(false)
    }),
    ("viewer-media-video", |state| state.scene_viewer_media(true)),
    ("viewer-csv", |state| state.scene_viewer_csv(false)),
    ("viewer-csv-editing", |state| state.scene_viewer_csv(true)),
    ("light-viewer-csv", |state| {
        state.set_theme(false);
        state.scene_viewer_csv(false);
    }),
    ("viewer-svg", |state| {
        state.scene_open_file("assets/lumen-mark.svg");
    }),
    ("viewer-mermaid", |state| state.scene_viewer_mermaid()),
    ("editor-minimap", |state| {
        state.scene_editor_minimap_blame(false)
    }),
    ("editor-blame", |state| {
        state.scene_editor_minimap_blame(true)
    }),
    ("editor-conflict", |state| state.scene_editor_conflict()),
    ("light-editor-conflict", |state| {
        state.set_theme(false);
        state.scene_editor_conflict();
    }),
    ("editor-compare", |state| state.scene_editor_compare()),
    ("terminal-chips", |state| state.scene_terminal_chips()),
    ("settings-terminal-themes", |state| {
        state.app.settings_ui.prefs.terminal_scheme = "nordic-fjord".to_owned();
        state.apply_terminal_preferences();
        state.show_settings_anchor(crate::SettingsPane::Terminal, "terminal-themes");
    }),
    ("scm-image-diff", |state| state.scene_scm_image_diff(0)),
    ("scm-image-diff-onion", |state| {
        state.scene_scm_image_diff(1)
    }),
    ("scm-image-diff-swipe", |state| {
        state.scene_scm_image_diff(2)
    }),
];

impl State {
    /// The MCP pane with two servers (one disabled) and the add form open.
    fn scene_settings_mcp(&mut self) {
        use crate::SettingsField as F;
        self.show_settings_pane(crate::SettingsPane::Mcp);
        for (name, target, args) in [
            ("files", "npx", "-y @scope/files-server"),
            ("docs", "https://mcp.invalid/docs", ""),
        ] {
            self.mcp_form_open(None);
            self.settings_set_text(F::McpName, name);
            self.settings_set_text(F::McpTarget, target);
            self.settings_set_text(F::McpArgs, args);
            self.mcp_form_submit();
        }
        self.mcp_set_enabled("docs", false);
        self.mcp_form_open(None);
        self.settings_set_text(F::McpName, "search");
        self.settings_set_text(F::McpTarget, "uvx");
    }
}

impl State {
    /// A 20,000-line file scrolled to line 15,000 (rows wrap, so by wrapped rows): the viewer builds
    /// the visible rows only and the scrollbar thumb sits about three quarters down. The text is synthetic, so the scene needs no file.
    /// A viewer a scene filled directly gets its buffer tab and the centre pane, like an opened file.
    pub(crate) fn scene_adopt_viewer(&mut self) {
        self.finish_opened_tab();
        if let Some(path) = self
            .preview
            .viewer
            .as_ref()
            .map(|viewer| viewer.path.clone())
        {
            self.show_editor_centre(&path);
        }
    }

    /// Pick which upload dialog the browser prompt scene shows.
    pub fn scene_set_file_chooser(&mut self, available: bool) {
        self.preview.browser_ui.file_chooser = available;
    }

    /// Why the last scene could not be built, for `AppSpec::scene_failure`.
    pub fn scene_failure(&self) -> Option<String> {
        self.host.scene_failure.clone()
    }

    /// Open a workspace file for a scene and wait (bounded) until it lands in a tab.
    pub(crate) fn scene_open_file(&mut self, path: &str) {
        self.open_file(path);
        for _ in 0..200 {
            self.tick();
            if self
                .preview
                .viewer
                .as_ref()
                .is_some_and(|viewer| viewer.path == path)
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.host.scene_failure = Some(format!("the file {path} never opened in this workspace"));
    }

    /// One strip holding every kind of centre tab: a chat, a terminal, a pinned file, an edited
    /// file, a permanent file and an italic preview tab in front, with the explorer beside it.
    fn scene_centre_tabs(&mut self) {
        self.layout
            .bench
            .open_in_primary_after(TabKind::Terminal, Some(&self.tabs().active.clone()));
        self.scene_open_file("crates/framework/src/lib.rs");
        self.pin_editor_tab(0);
        self.scene_open_file("docs/guide/files.md");
        self.scene_open_file("Cargo.toml");
        self.open_file_preview("README.md");
        for _ in 0..200 {
            self.tick();
            if self
                .preview
                .viewer
                .as_ref()
                .is_some_and(|viewer| viewer.path == "README.md")
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // Edit a buffer behind the front tab (a dirty buffer blocks opening another file).
        if let Some(index) = self.editor_tab_for_path("docs/guide/files.md") {
            self.switch_editor_tab(index);
            self.enter_edit_mode();
            self.handle_key(lumen_input::KeyInput::Text("// ".into()));
        }
        self.select_tab_kind(TabKind::Editor("README.md".into()));
        self.sync_centre_tabs();
    }

    /// A Markdown page in its reading view next to its source tab.
    fn scene_centre_markdown(&mut self) {
        self.scene_open_file("crates/framework/src/lib.rs");
        self.scene_viewer_preview();
    }

    /// The old placement: with "Open files in side panel" on the inspector hosts the viewer.
    fn scene_viewer_side_panel(&mut self) {
        self.set_open_files_in_side_panel(true);
        self.scene_open_file("crates/framework/src/lib.rs");
        self.scene_open_file("docs/guide/files.md");
    }

    /// Two open buffers with a dirty dot on the edited one, README in front.
    fn scene_editor_tabs(&mut self) {
        self.scene_open_file("crates/framework/src/lib.rs");
        self.scene_open_file("docs/guide/files.md");
        self.switch_editor_tab(0);
        self.enter_edit_mode();
        self.handle_key(lumen_input::KeyInput::Text("// ".into()));
        self.switch_editor_tab(1);
    }

    /// Pinned tabs on the left, a permanent buffer and an italic preview tab in front.
    fn scene_editor_tabs_pinned(&mut self) {
        self.scene_open_file("crates/framework/src/lib.rs");
        self.pin_editor_tab(0);
        self.scene_open_file("docs/guide/files.md");
        self.scene_open_file("Cargo.toml");
        self.switch_editor_tab(1);
        self.open_file_preview("README.md");
        for _ in 0..200 {
            self.tick();
            if self
                .preview
                .viewer
                .as_ref()
                .is_some_and(|viewer| viewer.path == "README.md")
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The Ctrl+Tab switcher overlay over three open editor tabs.
    fn scene_editor_tabs_switcher(&mut self) {
        // The overlay times out 1.6s after its last step: pin the clock so a slow render sees it.
        self.store.clock.freeze();
        self.scene_open_file("crates/framework/src/lib.rs");
        self.scene_open_file("docs/guide/files.md");
        self.scene_open_file("Cargo.toml");
        self.switch_editor_tab(0);
        self.set_focus(crate::types::FocusArea::Viewer);
        self.cycle_editor_tab(1);
    }

    /// Two panes side by side with different buffers.
    fn scene_editor_split(&mut self) {
        self.scene_open_file("crates/framework/src/lib.rs");
        self.scene_open_file("docs/guide/files.md");
        self.switch_editor_tab(0);
        self.toggle_split_editor();
        self.split_show_path("docs/guide/files.md");
        self.focus_split_pane();
        for _ in 0..4 {
            self.split_key_scroll(&lumen_input::KeyInput::Down);
        }
    }

    /// The Go to Symbol overlay over a real source file.
    fn scene_editor_symbols(&mut self) {
        self.scene_open_file("crates/framework/src/lib.rs");
        self.open_go_to_symbol();
        self.handle_key(lumen_input::KeyInput::Text("ap".into()));
    }

    /// JSON shown as a table with its columns and rows.
    fn scene_editor_table(&mut self) {
        use crate::types::{FocusArea, ViewerState};
        let lines = vec![
            "[".to_owned(),
            "  {\"name\": \"lumen-core\", \"kind\": \"lib\", \"lines\": 1820},".to_owned(),
            "  {\"name\": \"lumen-editor\", \"kind\": \"lib\", \"lines\": 2410},".to_owned(),
            "  {\"name\": \"lumen-state\", \"kind\": \"lib\", \"lines\": 3150},".to_owned(),
            "  {\"name\": \"lumen\", \"kind\": \"bin\", \"lines\": 980}".to_owned(),
            "]".to_owned(),
        ];
        self.preview.viewer = Some(ViewerState {
            rev: 1,
            path: "crates.json".into(),
            is_binary: false,
            size: 240,
            lines: Arc::new(lines),
            image_png: None,
            encoding: None,
            eol: None,
            truncated: false,
            search: String::new(),
            search_matches: Vec::new(),
            search_index: 0,
            selected_line: None,
        });
        self.layout.inspector_open = true;
        self.preview.viewer_preview = false;
        self.set_focus(FocusArea::Viewer);
        self.scene_adopt_viewer();
        if !self.viewer_table_active() {
            self.toggle_table_view();
        }
    }

    /// A progressive JPEG opened from the repository renders as a decoded image preview.
    fn scene_editor_jpeg(&mut self) {
        self.scene_open_file("crates/lumen-editor/tests/fixtures/photo.jpg");
    }

    /// A lossy WebP with an alpha plane opened from the repository renders as a decoded preview.
    fn scene_editor_webp(&mut self) {
        self.scene_open_file("crates/lumen-editor/tests/fixtures/photo.webp");
    }

    /// An animated GIF opened in the viewer: checkerboard, transport row and one fixed frame.
    fn scene_viewer_image_anim(&mut self) {
        self.scene_open_file("crates/lumen-editor/tests/fixtures/tiles.gif");
        self.image_frame_step(2);
    }

    /// An animated PNG opened at 100% zoom in the viewer: frame two of the three-frame loop.
    fn scene_viewer_image_apng(&mut self) {
        self.scene_open_file("crates/lumen-editor/tests/fixtures/tiles.png");
        self.image_frame_step(1);
        self.image_zoom_actual();
    }

    /// A Rust function scrolled past its header: the enclosing symbol stays pinned at the top.
    fn scene_editor_sticky(&mut self) {
        use crate::types::{FocusArea, ViewerState};
        let mut lines = vec!["pub fn render_frame() {".to_owned()];
        lines.extend((0..60).map(|i| format!("    let row_{i} = compute_row({i});")));
        lines.push("}".to_owned());
        self.preview.viewer = Some(ViewerState {
            rev: 1,
            path: "frame.rs".into(),
            is_binary: false,
            size: lines.iter().map(String::len).sum::<usize>() as u64,
            lines: Arc::new(lines),
            image_png: None,
            encoding: None,
            eol: None,
            truncated: false,
            search: String::new(),
            search_matches: Vec::new(),
            search_index: 0,
            selected_line: None,
        });
        self.layout.inspector_open = true;
        self.preview.viewer_preview = false;
        self.set_focus(FocusArea::Viewer);
        self.scene_adopt_viewer();
        self.preview.viewer_scroll = self.viewer_scroll_for_line(30);
    }

    /// Find in the editor with every match selected as a multi-cursor selection.
    fn scene_editor_find_cursors(&mut self) {
        self.scene_open_file("crates/framework/src/lib.rs");
        self.enter_edit_mode();
        self.open_editor_bar(crate::editor::BarKind::Find);
        for ch in "let ".chars() {
            self.handle_key(lumen_input::KeyInput::Text(ch.to_string()));
        }
        self.select_all_matches();
    }

    /// A column (box) selection over a block of lines in edit mode.
    fn scene_editor_box(&mut self) {
        use lumen_core::textfield::boundary;
        self.scene_open_file("crates/lumen-editor/src/fold.rs");
        self.enter_edit_mode();
        let text = self
            .code
            .editor
            .as_ref()
            .map(|editor| editor.text.clone())
            .unwrap_or_default();
        let offset = |line: usize, column: usize| -> usize {
            let mut at = 0usize;
            for _ in 0..line {
                at = text[at..].find('\n').map_or(text.len(), |i| at + i + 1);
            }
            let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
            boundary::at_column(&text, at, column.min(text[at..end].chars().count()))
        };
        let (first, last) = ((4usize, 4usize), (16usize, 26usize));
        self.multi_start_box_selection(offset(first.0, first.1));
        self.multi_extend_box_selection(offset(last.0, last.1));
    }

    /// The Markdown reading view of a real guide page.
    fn scene_viewer_preview(&mut self) {
        self.scene_open_file("docs/guide/files.md");
        if !self.inspector().viewer_preview {
            self.toggle_viewer_preview();
        }
    }

    fn scene_viewer_large(&mut self) {
        use crate::types::{FocusArea, ViewerState};
        let lines = (1..=20_000)
            .map(|n| format!("let line_{n} = {n} * 2; // row {n} of 20000"))
            .collect::<Vec<_>>();
        self.preview.viewer = Some(ViewerState {
            rev: 1,
            path: "large.rs".into(),
            is_binary: false,
            size: 1_000_000,
            lines: Arc::new(lines),
            image_png: None,
            encoding: None,
            eol: None,
            truncated: false,
            search: String::new(),
            search_matches: Vec::new(),
            search_index: 0,
            selected_line: None,
        });
        self.layout.inspector_open = true;
        self.preview.viewer_preview = false;
        self.scene_adopt_viewer();
        self.preview.viewer_scroll = self.viewer_scroll_for_line(14_999);
        self.set_focus(FocusArea::Viewer);
    }

    /// A terminal tab with no shell session yet: the empty pane with its Restart control.
    pub(crate) fn scene_terminal_empty(&mut self) {
        self.layout.bench.show_in_primary(TabKind::Terminal);
        self.sync_open_tabs();
        self.terms.terminal_error = None;
    }

    /// The browser panel showing the page-unavailable state after losing its connection.
    fn scene_browser_error(&mut self) {
        self.scene_browser_live();
        self.preview.browser_ui.downloads.clear();
        self.preview.browser_ui.preedit.clear();
        self.preview.browser_ui.notice = Some("The DevTools port stopped answering".into());
        self.preview.browser_ui.page.loading = false;
        self.preview.browser_ui.load_progress = 0.0;
        self.preview.browser_ui.status = lumen_integrations::browser::BrowserStatus::Disconnected {
            port: Some(9222),
            reason: "The browser closed the connection".into(),
        };
        self.status =
            StatusMessage::error(crate::browser_status_text(&self.preview.browser_ui.status));
    }

    /// A terminal split with a second chat docked beneath the second group.
    fn scene_nested_split(&mut self) {
        let chat = self.active_session().map(|session| session.id.clone());
        self.new_session();
        let second = self.active_session().map(|session| session.id.clone());
        // Two empty chats would both draw the landing page.
        self.push_system("Ready to review.");
        if let Some(index) = self
            .chats
            .sessions
            .iter()
            .position(|session| Some(&session.id) == chat.as_ref())
        {
            self.select_session(index);
        }
        self.open_tab_in_split(TabKind::Terminal, SplitAxis::Horizontal);
        if let Some(group) = self
            .dock()
            .leaf_groups()
            .into_iter()
            .find(|group| *group != 0)
        {
            self.open_tab_in_split_at(
                TabKind::Session(second.unwrap_or_default()),
                group,
                DockEdge::Bottom,
            );
        }
    }

    pub(crate) fn scene_inbox_items(&mut self) {
        let session_id = self
            .active_session()
            .map(|session| session.id.clone())
            .unwrap_or_default();
        let title = self
            .active_session()
            .map(|session| session.title.clone())
            .unwrap_or_else(|| "Session".into());
        self.push_inbox(
            &crate::i18n::tr_with(
                "state.msg.turn_complete_title",
                &[("title", &shorten(&title, 42))],
            ),
            "Finished the request and updated the workspace.",
            "turn",
            &session_id,
        );
        self.push_inbox(
            "Review PR #42",
            "Needs your approval before merging the reconnect fix.",
            "bot",
            &session_id,
        );
        self.push_inbox(
            "Worker #2 Done",
            "Implemented the fix and verified targeted tests.",
            "agent",
            &session_id,
        );
        self.push_inbox(
            "Reviewer #1 Done",
            "Found one regression risk in the reconnect loop.",
            "agent",
            &session_id,
        );
        self.push_inbox(
            "Approval needed",
            "Run cargo test --offline --workspace before committing.",
            "approval",
            &session_id,
        );
        self.push_inbox(
            "Background command failed",
            "cargo nextest run --offline -p lumen exited with code 101.",
            "error",
            &session_id,
        );
        // Seed two paired clients so the Activity page shows its paired-clients section.
        let now = self.display_now_secs();
        let devices = serde_json::json!({
            "devices": [
                {
                    "id": "phone-1",
                    "name": "Ada's iPhone",
                    "token_hash": "00",
                    "created_unix": now.saturating_sub(86_400),
                    "last_seen_unix": now.saturating_sub(240)
                },
                {
                    "id": "tablet-1",
                    "name": "Desk iPad",
                    "token_hash": "00",
                    "created_unix": now.saturating_sub(3 * 86_400),
                    "last_seen_unix": now.saturating_sub(7_200)
                }
            ]
        });
        let _ = std::fs::create_dir_all(&self.host.data_dir);
        let _ = std::fs::write(
            self.host.data_dir.join("companion.json"),
            serde_json::to_string_pretty(&devices).unwrap_or_default(),
        );
        self.mobile_refresh_devices();
        self.open_inbox();
    }

    pub(crate) fn scene_approval(&mut self) {
        self.scene_multi_agent();
        if let Ok(mut inner) = self.chat.approval.gate.inner.lock() {
            let id = self
                .chat
                .approval
                .gate
                .next_id
                .fetch_add(1, Ordering::Relaxed)
                + 1;
            inner.pending.push(Arc::new(PendingApproval {
                id,
                tool: "run_command".into(),
                preview: None,
                detail: "cargo test --offline --workspace -- --nocapture".into(),
                owner: MAIN_TURN_OWNER,
            }));
        }
        self.simulate_turn(None);
        self.status = StatusMessage::info("Waiting for approval");
    }

    pub(crate) fn scene_approval_diff(&mut self) {
        self.scene_multi_agent();
        use lumen_provider::{
            ApprovalPreview, ChangeKind, ChangeKindLine, PreviewFile, PreviewHunk, PreviewLine,
        };
        let preview = ApprovalPreview {
            files: vec![
                PreviewFile {
                    path: "crates/provider/src/native/fs_tools.rs".into(),
                    kind: ChangeKind::Modified,
                    base_hash: Some("0f1e2d3c4b5a69788796a5b4c3d2e1f0".into()),
                    added: 2,
                    removed: 1,
                    hunks: vec![PreviewHunk {
                        id: "f0.h0".into(),
                        header: "@@ -412,7 +412,8 @@ fn write_file(".into(),
                        old_start: 412,
                        old_count: 5,
                        new_start: 412,
                        new_count: 6,
                        lines: vec![
                            PreviewLine {
                                kind: ChangeKindLine::Context,
                                old: Some(412),
                                new: Some(412),
                                text: "let target = resolve_tool_path(root, path, allow_outside)?;"
                                    .into(),
                            },
                            PreviewLine {
                                kind: ChangeKindLine::Removed,
                                old: Some(413),
                                new: None,
                                text: "let bytes = content.as_bytes();".into(),
                            },
                            PreviewLine {
                                kind: ChangeKindLine::Added,
                                old: None,
                                new: Some(413),
                                text: "let bytes = keep_line_endings(&target, content);".into(),
                            },
                            PreviewLine {
                                kind: ChangeKindLine::Added,
                                old: None,
                                new: Some(414),
                                text: "let hash = content_hash(&bytes);".into(),
                            },
                            PreviewLine {
                                kind: ChangeKindLine::Context,
                                old: Some(414),
                                new: Some(415),
                                text: "match write_atomic(&target, &bytes) {".into(),
                            },
                        ],
                    }],
                    unseen: None,
                },
                PreviewFile {
                    path: "crates/provider/src/native/line_endings.rs".into(),
                    kind: ChangeKind::Added,
                    base_hash: None,
                    added: 2,
                    removed: 0,
                    hunks: vec![PreviewHunk {
                        id: "f1.h0".into(),
                        header: "@@ -0,0 +1,2 @@".into(),
                        old_start: 0,
                        old_count: 0,
                        new_start: 1,
                        new_count: 2,
                        lines: [
                            "/// Text written with the line endings the file already has.",
                            "pub fn keep_line_endings(path: &Path, text: &str) -> Vec<u8> {",
                        ]
                        .into_iter()
                        .zip(1..)
                        .map(|(text, at)| PreviewLine {
                            kind: ChangeKindLine::Added,
                            old: None,
                            new: Some(at),
                            text: text.into(),
                        })
                        .collect(),
                    }],
                    unseen: None,
                },
            ],
            truncated: false,
            full: Default::default(),
        };
        if let Ok(mut inner) = self.chat.approval.gate.inner.lock() {
            let id = self
                .chat
                .approval
                .gate
                .next_id
                .fetch_add(1, Ordering::Relaxed)
                + 1;
            inner.pending.push(Arc::new(PendingApproval {
                id,
                tool: "apply_patch".into(),
                preview: Some(preview),
                detail: "apply_patch 2 file section(s)".into(),
                owner: MAIN_TURN_OWNER,
            }));
        }
        self.simulate_turn(None);
        self.status = StatusMessage::info("Waiting for approval");
    }

    /// Pretend a turn runs, streaming into `slot` (view tests): a turn with no provider behind it.
    pub fn simulate_turn(&mut self, slot: Option<(usize, usize)>) {
        self.end_simulated_turn();
        let index = slot.map_or_else(|| self.active_index(), |(session, _)| session);
        let id = self
            .chats
            .sessions
            .get(index)
            .map(|session| session.id.clone())
            .unwrap_or_default();
        // No slot: an index no message has, so nothing is drawn as streaming.
        let mut run = crate::turn_machine::Run::new(
            None,
            Arc::new(AtomicBool::new(false)),
            self.ws.cwd.clone(),
            slot.map_or(usize::MAX, |(_, message)| message),
        );
        run.id = self.chat.turn.next_id();
        let _ = self.chat.turn.begin(&id, run);
    }

    /// End a [`State::simulate_turn`].
    pub fn end_simulated_turn(&mut self) {
        for id in self.chat.turn.sessions() {
            self.chat.turn.abort(&id);
        }
    }

    pub(crate) fn scene_approval_full(&mut self) {
        if let Ok(mut inner) = self.chat.approval.gate.inner.lock() {
            let id = self
                .chat
                .approval
                .gate
                .next_id
                .fetch_add(1, Ordering::Relaxed)
                + 1;
            inner.pending.push(Arc::new(PendingApproval {
                id,
                tool: "plan_review".into(),
                preview: None,
                detail: "Edit 3 files in apps/lumen/src and run cargo test".into(),
                owner: MAIN_TURN_OWNER,
            }));
        }
        self.simulate_turn(None);
        self.status = StatusMessage::info("Waiting for approval");
    }

    pub(crate) fn scene_worker_sheet(&mut self) {
        self.scene_multi_agent();
        self.open_worker_sheet(2);
    }

    pub(crate) fn scene_context_menu(&mut self) {
        self.handle_context(700.0, 180.0, Some("session.0".into()));
    }

    /// The Context panel open over a seeded session with tool activity and usage.
    pub(crate) fn scene_context_panel(&mut self) {
        if let Some(session) = self.active_session_mut()
            && !session
                .messages
                .iter()
                .any(|msg| crate::model::is_compact_summary(&msg.text))
        {
            let mut pinned = crate::model::Msg::system(format!(
                "{}\n- User: make the stream reconnect after silence\n- Assistant: updated stream.ts and backoff.ts",
                crate::model::COMPACT_MARKER
            ));
            pinned.tokens = 320;
            pinned.cached_tokens = 256;
            pinned.cost_usd = 0.0012;
            session.messages.insert(0, pinned);
            session.updated = lumen_core::timeutil::now_secs();
        }
        self.open_context_panel();
    }

    pub(crate) fn scene_app_menu_recent(&mut self) {
        if self.ws.recent_workspaces.is_empty() {
            self.ws
                .recent_workspaces
                .push(self.ws.cwd.to_string_lossy().into_owned());
        }
        if self.ws.recent_files.is_empty() {
            self.ws
                .recent_files
                .push("crates/framework/src/lib.rs".into());
        }
        self.toggle_app_menu_title(crate::AppMenuId::File);
        self.app_menu_open_submenu(3);
    }

    pub(crate) fn scene_multi_agent(&mut self) {
        let now = Instant::now();
        self.fleet.agents.push(AgentRun {
            id: 1,
            role: AgentRole::Scout,
            title: "Trace reconnect and backoff paths".into(),
            prompt: "Trace reconnect and backoff paths in stream.ts and backoff.ts".into(),
            status: RunState::Done,
            detail: "Completed".into(),
            output: "stream.ts relies on a 10s heartbeat with no silence failure; backoff.ts resets delay on every message. session.updated can arrive before the initial list fetch.".into(),
            tokens: 1840,
            cost_usd: 0.004,
            elapsed_secs: 4,
            rx: None,
            cancel: Arc::new(AtomicBool::new(false)),
            started: now,
            finished_secs: Some(4),
            writes_in: None,
        });
        self.fleet.agents.push(AgentRun {
            id: 2,
            role: AgentRole::Reviewer,
            title: "Review sidebar store ordering race".into(),
            prompt: "Review sidebar store ordering race".into(),
            status: RunState::Running,
            detail: "read_file apps/lumen/src/state.rs · running".into(),
            output: "Checking session.updated handling against the initial list fetch…".into(),
            tokens: 640,
            cost_usd: 0.001,
            elapsed_secs: 3,
            rx: None,
            cancel: Arc::new(AtomicBool::new(false)),
            started: now,
            // Pinned: a live run counts seconds from `started`, so the sheet and the sidebar row
            // would read "1s" in a snapshot taken a second late instead of the "0s" they show.
            finished_secs: Some(0),
            writes_in: None,
        });
        self.fleet.continue_run_ids_after(2);
        self.fleet.selected_agent = Some(2);
        self.status = StatusMessage::info("Reviewing sidebar ordering race…");
    }
}
