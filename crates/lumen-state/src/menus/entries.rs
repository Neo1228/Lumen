//! Menu content per element key.

use std::path::Path;

use lumen_core::dock::SplitAxis;
use lumen_core::tabs::TabKind;

use crate::State;
use crate::dashboard::DashboardLane;
use crate::model::RoleKind;
use crate::tabs::{parse_dock_tab_key, tab_id_from_kind};
use crate::workspaces::TabAction;

use super::{MenuAction, MenuEntry, after_separator, disabled_unless, entry};

/// Key prefix of the menu listing the inspector tabs that did not fit the activity bar.
pub(super) const INSPECTOR_TABS_MENU: &str = "inspector.tabs.more:";

impl State {
    /// Rows of the menu opened on the element key `key`: `session.<index>`, `file.<path>`,
    /// `dir.<path>`, tab keys (`tab.*`, `dock.<n>.tab.*`), message keys (`msg.hit.*`,
    /// `msg.act.*`), terminal and inbox keys, and the app menu for everything else.
    pub fn context_menu_entries(&self, key: &str) -> Vec<MenuEntry> {
        if key.starts_with(crate::input::layers::TEXT_MENU) {
            return text_menu_entries();
        }
        if let Some(mut rows) = self.keyed_menu_entries(key) {
            rows.extend(self.plugin_context_rows(key));
            return rows;
        }
        app_menu()
    }

    /// Whether element `key` has a menu of its own.
    pub(super) fn has_keyed_menu(&self, key: &str) -> bool {
        self.keyed_menu_entries(key).is_some()
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one scene fixture / exhaustive menu router and fixture data"
    )]
    fn keyed_menu_entries(&self, key: &str) -> Option<Vec<MenuEntry>> {
        if let Some(rows) = self.row_menu_entries(key) {
            return Some(rows);
        }
        if let Some(rows) = self.pick_menu_entries(key) {
            return Some(rows);
        }
        if key == crate::browser::PAGE_MENU_KEY {
            return Some(self.page_menu_entries());
        }
        if key == crate::terminal::LINK_MENU_KEY {
            return Some(self.terminal_link_menu_entries());
        }
        if let Some(file) = key.strip_prefix("notes.row.") {
            let path = format!("{}/{file}", crate::notes::NOTES_DIR);
            return Some(vec![
                entry("Rename", MenuAction::RenameNote(file.to_owned())),
                MenuEntry {
                    destructive: true,
                    ..after_separator(entry(
                        "Move Note to Trash",
                        MenuAction::DeleteTargets {
                            path,
                            is_dir: false,
                        },
                    ))
                },
            ]);
        }
        if key == "files.toolbar" {
            return Some(super::file_menu::toolbar_menu_entries(self));
        }
        if let Some(hidden) = key.strip_prefix(INSPECTOR_TABS_MENU) {
            return Some(hidden.split(',').filter_map(inspector_tab_entry).collect());
        }
        // The floating terminal's trigger: the status bar button and the terminal toolbar toggle.
        if key == "status.floating" || key.ends_with("terminal.floating") {
            return Some(vec![
                entry(
                    &lumen_i18n::tr("terminal_browser.floating.reset_layout"),
                    MenuAction::ResetFloatingTerminalLayout,
                ),
                after_separator(entry(
                    &lumen_i18n::tr("terminal_browser.floating.hide"),
                    MenuAction::HideFloatingTerminal,
                )),
            ]);
        }
        if key == "tab.new" {
            return Some(self.new_tab_menu_entries());
        }
        if let Some(path) = key.strip_prefix(crate::dashboard::LANE_MENU_PREFIX) {
            return self.dashboard_lane_menu_entries(path);
        }
        if key == "titlebar.drag" || key == "titlebar.app_name" {
            return Some(vec![entry(
                "Hide App Name",
                MenuAction::HideTitlebarAppName,
            )]);
        }
        if let Some(rows) = self.repo_header_menu_entries(key) {
            return Some(rows);
        }
        if key == "section.workspaces.toggle" {
            return Some(self.projects_section_menu_entries());
        }
        if key == "rail.account" {
            let (done, total) = self.setup_guide_progress();
            return Some(vec![
                entry(
                    &lumen_i18n::tr_args(
                        "korean.menu.milestones",
                        &[
                            ("done", lumen_i18n::Arg::Usize(done)),
                            ("total", lumen_i18n::Arg::Usize(total)),
                        ],
                    ),
                    MenuAction::OpenSetupGuide,
                ),
                after_separator(entry("Settings", MenuAction::OpenSettings)),
                after_separator(entry("Keyboard shortcuts", MenuAction::OpenShortcutsSheet)),
                entry("Help", MenuAction::OpenHelp),
                entry("Show onboarding", MenuAction::ShowOnboarding),
            ]);
        }
        if key == "rail.more" {
            let shown = self.rail_shown(self.sidebar_height());
            let prefs = self.pane_prefs();
            let mut rows = Vec::new();
            if prefs.show_tasks_button && !shown[0] {
                rows.push(entry("Tasks", MenuAction::OpenTasks));
            }
            if prefs.show_automations_button && !shown[1] {
                rows.push(entry("Automations", MenuAction::OpenAutomations));
            }
            if prefs.show_artifacts_button && !shown[2] {
                rows.push(entry("Artifacts", MenuAction::OpenArtifacts));
            }
            if prefs.show_skills_button && !shown[3] {
                rows.push(entry("Skills", MenuAction::OpenSkills));
            }
            if prefs.show_plugins_button && !shown[4] {
                rows.push(entry("Plugins", MenuAction::OpenPlugins));
            }
            if prefs.show_mobile_button && !shown[5] {
                rows.push(entry("Mobile", MenuAction::OpenMobile));
            }
            if !shown[6] {
                rows.push(entry(
                    "Reveal current workspace",
                    MenuAction::RevealCurrentWorkspace,
                ));
            }
            rows.push(entry("Usage", MenuAction::ToggleUsagePanel));
            let toggle_label = |on: bool, name: &str| {
                let id = if on {
                    "korean.menu.hide_2"
                } else {
                    "korean.menu.show"
                };
                let name = lumen_i18n::tr_source(name);
                lumen_i18n::tr_args(id, &[("name", lumen_i18n::Arg::Str(&name))])
            };
            rows.push(after_separator(entry(
                &toggle_label(prefs.show_tasks_button, "Tasks"),
                MenuAction::ToggleRailTasks,
            )));
            rows.push(entry(
                &toggle_label(prefs.show_automations_button, "Automations"),
                MenuAction::ToggleRailAutomations,
            ));
            rows.push(entry(
                &toggle_label(prefs.show_artifacts_button, "Artifacts"),
                MenuAction::ToggleRailArtifacts,
            ));
            rows.push(entry(
                &toggle_label(prefs.show_skills_button, "Skills"),
                MenuAction::ToggleRailSkills,
            ));
            rows.push(entry(
                &toggle_label(prefs.show_plugins_button, "Plugins"),
                MenuAction::ToggleRailPlugins,
            ));
            rows.push(entry(
                &toggle_label(prefs.show_mobile_button, "Mobile"),
                MenuAction::ToggleRailMobile,
            ));
            rows.push(entry(
                &toggle_label(prefs.rail_auto_hide, "auto-hide rail"),
                MenuAction::ToggleRailAutoHide,
            ));
            if let Some(first) = rows.first_mut() {
                first.separator_before = false;
            }
            let mut tail = vec![
                entry("New terminal", MenuAction::OpenTerminalTab),
                entry("New workspace", MenuAction::NewWorkspace),
                after_separator(entry("Launch agent", MenuAction::OpenAgentCatalog)),
                after_separator(entry("Settings", MenuAction::OpenSettings)),
            ];
            if !rows.is_empty() {
                tail[0].separator_before = true;
            }
            rows.extend(tail);
            if let Some(first) = rows.first_mut() {
                first.separator_before = false;
            }
            return Some(rows);
        }
        if let Some(index) = key
            .strip_prefix("session.")
            .and_then(|text| text.parse::<usize>().ok())
        {
            return self.session_menu_entries(index);
        }
        if let Some(id) = key.strip_prefix(SESSION_ID_KEY) {
            // A chat that is gone leaves an empty menu rather than another chat's rows.
            return self.session_menu_entries(self.chats.session_position(id)?);
        }
        if let Some(rows) = self.scm_menu_entries(key) {
            return Some(rows);
        }
        if key.starts_with("edit.")
            || key.starts_with("split.line.")
            || (key.starts_with("foldline.") && self.code.edit_mode)
        {
            return Some(editor_body_menu_entries());
        }
        if let Some(line) = key
            .strip_prefix("viewline.")
            .and_then(|text| text.parse::<usize>().ok())
        {
            return Some(vec![entry(
                "Add to Chat",
                MenuAction::AddSelectionToChat { line: Some(line) },
            )]);
        }
        if key.starts_with("viewer.page") {
            return Some(vec![disabled_unless(
                entry("Add selection to chat", MenuAction::QuoteChatSelection),
                self.has_chat_selection(),
            )]);
        }
        if let Some(path) = key.strip_prefix("file.") {
            return Some(super::file_menu::path_menu_entries(self, path, false));
        }
        if let Some(path) = key.strip_prefix("dir.") {
            return Some(super::file_menu::path_menu_entries(self, path, true));
        }
        if let Some(rows) = self.editor_tab_menu_entries(key) {
            return Some(rows);
        }
        if let Some(rows) = self.tab_menu_entries(key) {
            return Some(rows);
        }
        if let Some(index) = workspace_card_index(key) {
            return self.workspace_menu_entries(index);
        }
        if let Some(rows) = self.message_menu_entries(key) {
            return Some(rows);
        }
        // The terminal and inbox bodies repeat inside a dock pane as `dock.<n>.<key>`.
        let local = strip_dock_prefix(key);
        if local.starts_with("terminal.") {
            return Some(self.terminal_menu_entries());
        }
        if let Some(id) = local.strip_prefix(INBOX_ID_KEY) {
            let index = self
                .attention
                .inbox
                .iter()
                .position(|item| item.id.to_string() == id)?;
            return self.inbox_menu_entries(index);
        }
        local
            .strip_prefix("inbox.entry.")
            .and_then(|text| text.parse::<usize>().ok())
            .and_then(|index| self.inbox_menu_entries(index))
    }

    /// Rows that shift under an open menu (a phone prompt inserts a chat on top) are keyed by
    /// identity from the moment the menu opens.
    pub(crate) fn stable_menu_key(&self, key: &str) -> String {
        if let Some(session) = key
            .strip_prefix("session.")
            .and_then(|text| text.parse::<usize>().ok())
            .and_then(|index| self.chats.sessions.get(index))
        {
            return format!("{SESSION_ID_KEY}{}", session.id);
        }
        if let Some(item) = strip_dock_prefix(key)
            .strip_prefix("inbox.entry.")
            .and_then(|text| text.parse::<usize>().ok())
            .and_then(|index| self.attention.inbox.get(index))
        {
            return format!("{INBOX_ID_KEY}{}", item.id);
        }
        key.to_owned()
    }

    fn terminal_menu_entries(&self) -> Vec<MenuEntry> {
        self.terminal_context_entries()
    }
}

/// The row of the overflow menu for the tab stored as `name` (`checks` is the checks panel).
fn inspector_tab_entry(name: &str) -> Option<MenuEntry> {
    use crate::InspectorTab;
    if name == "checks" {
        return Some(entry(
            &lumen_i18n::tr("forge.checks.checks"),
            MenuAction::ShowInspectorChecks,
        ));
    }
    let tab = InspectorTab::parse(name)?;
    let label = lumen_i18n::tr(tab.label_id());
    Some(entry(&label, MenuAction::ShowInspectorTab(tab)))
}

mod dashboard;
mod editor_tab;
mod inbox;
mod message;
mod projects;
mod session;
mod workspace;
use editor_tab::{editor_body_menu_entries, run_menu_entry, strip_dock_prefix, text_menu_entries};
use inbox::INBOX_ID_KEY;
use session::SESSION_ID_KEY;
use workspace::{workspace_card_index, workspace_status_items};

fn app_menu() -> Vec<MenuEntry> {
    vec![
        entry(crate::model::NEW_SESSION_TITLE, MenuAction::NewSession),
        entry("Toggle sidebar", MenuAction::ToggleSidebar),
        entry("Toggle inspector", MenuAction::ToggleInspector),
        entry("Split with terminal", MenuAction::SplitWithTerminal),
        entry("Settings", MenuAction::OpenSettings),
    ]
}

/// Chrome elements with no context menu of their own: right-clicking them opens nothing instead
/// of the generic app menu.
pub(super) fn is_menu_free_chrome(key: &str) -> bool {
    const PREFIXES: [&str; 6] = [
        "section.",
        "nav.",
        "sidebar.checklist.",
        "rail.",
        "status.",
        "workspaces.new",
    ];
    key != "rail.more"
        && key != "rail.account"
        && PREFIXES.iter().any(|prefix| key.starts_with(prefix))
}
