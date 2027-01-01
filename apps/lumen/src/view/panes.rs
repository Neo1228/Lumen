//! What each pane draws: one row per settings pane, full page and inspector tab. The model's
//! half of a pane is its row in `lumen-state`'s `pane_kinds.rs`.

use std::sync::LazyLock;

use crate::icons::{self, AppIcon};
use crate::state::{InspectorTab, PageKind, SettingsPane, State};
use crate::view::i18n::tr;
use crate::view::menu_icons;
use crate::view::prelude::*;
use crate::view::settings::rows::{self, SettingsCols};
use crate::view::settings::{
    about, accounts, agent, agent_cli, bots, browser, experimental, extensions, general,
    general_sub, glyphs, integrations, mcp, mobile, orchestration, quick, remote, repo, sharing,
    shortcuts, system, tasks, usage,
};
use crate::view::theme::{CONTROL_LARGE};

const PALETTE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 22a1 1 0 0 1 0-20 10 9 0 0 1 10 9 5 5 0 0 1-5 5h-2.25a1.75 1.75 0 0 0-1.4 2.8l.3.4a1.75 1.75 0 0 1-1.4 2.8z"/><circle cx="13.5" cy="6.5" r=".5" fill="currentColor"/><circle cx="17.5" cy="10.5" r=".5" fill="currentColor"/><circle cx="6.5" cy="12.5" r=".5" fill="currentColor"/><circle cx="8.5" cy="7.5" r=".5" fill="currentColor"/></svg>"#;
const KEYBOARD: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 8h.01"/><path d="M12 12h.01"/><path d="M14 8h.01"/><path d="M16 12h.01"/><path d="M18 8h.01"/><path d="M6 8h.01"/><path d="M7 16h10"/><path d="M8 12h.01"/><rect width="20" height="16" x="2" y="4" rx="2"/></svg>"#;
const SHIELD_CHECK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="m9 12 2 2 4-4"/></svg>"#;
const SMARTPHONE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="14" height="20" x="5" y="2" rx="2" ry="2"/><path d="M12 18h.01"/></svg>"#;
const INFO: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/></svg>"#;

/// Builds a settings pane's rows.
type Rows = fn(&State, SettingsCols, &str) -> Vec<El>;
/// Builds a page's scrolled body and its height at the given content width.
type PageBody = fn(&State, f32) -> (El, f32);

/// What a settings pane draws.
pub(in crate::view) struct SettingsView {
    /// Lucide glyph beside the pane's name in the settings sidebar.
    pub(in crate::view) icon: &'static str,
    /// The pane's rows, group markers included.
    pub(in crate::view) rows: Rows,
}

pub(in crate::view) fn settings_view(pane: SettingsPane) -> SettingsView {
    let (icon, rows): (_, Rows) = match pane {
        SettingsPane::General => (glyphs::HOUSE, |state, cols, kp| {
            match state.settings_ui().sub() {
                Some(sub) => general_sub::sub_rows(state, sub, cols, kp),
                None => general::general_rows(state, cols, kp),
            }
        }),
        SettingsPane::Appearance => (PALETTE, general::appearance_rows),
        SettingsPane::Notifications => (icons::svg(AppIcon::Inbox), general::notifications_rows),
        SettingsPane::Shortcuts => (KEYBOARD, |state, cols, kp| {
            let list = shortcuts::shortcuts_rows(state, cols.content_w, kp);
            rows::anchor_first_row(state, kp, "shortcuts", list)
        }),
        SettingsPane::Privacy => (SHIELD_CHECK, system::privacy_rows),
        SettingsPane::Sharing => (icons::svg(AppIcon::Share), sharing::sharing_rows),
        SettingsPane::Usage => (icons::svg(AppIcon::History), usage::usage_rows),
        SettingsPane::Agent => (icons::svg(AppIcon::Bot), |state, cols, kp| {
            let mut rows = agent_cli::agent_cli_rows(state, cols, kp);
            rows.extend(extensions::automations_rows(state, cols, kp));
            rows
        }),
        SettingsPane::Voice => (crate::view::composer_chrome::MIC, agent::dictation_rows),
        SettingsPane::Orchestration => (
            icons::svg(AppIcon::Workflow),
            orchestration::orchestration_rows,
        ),
        SettingsPane::Accounts => (icons::svg(AppIcon::UserRound), accounts::accounts_rows),
        SettingsPane::Bots => (icons::svg(AppIcon::Sparkles), bots::bots_rows),
        SettingsPane::Projects => (icons::svg(AppIcon::Folder), |state, cols, kp| {
            extensions::projects_rows(state, cols.content_w, kp)
        }),
        SettingsPane::Repository => (icons::svg(AppIcon::GitFork), repo::repository_rows),
        SettingsPane::Git => (icons::svg(AppIcon::GitBranch), repo::git_rows),
        SettingsPane::Editor => (icons::svg(AppIcon::FileCode), agent::editor_rows),
        SettingsPane::Terminal => (icons::svg(AppIcon::SquareTerminal), |state, cols, kp| {
            let mut rows = agent::terminal_rows(state, cols, kp);
            rows.extend(quick::quick_rows(state, cols, kp));
            rows
        }),
        SettingsPane::Integrations => (icons::svg(AppIcon::Plug), |state, cols, kp| {
            let mut rows = integrations::integrations_rows(state, cols, kp);
            rows.extend(tasks::tasks_rows(state, cols, kp));
            rows
        }),
        SettingsPane::Mcp => (icons::svg(AppIcon::Server), mcp::mcp_rows),
        SettingsPane::Plugins => (glyphs::BLOCKS, |state, cols, kp| {
            extensions::plugins_rows(state, cols.content_w, kp)
        }),
        SettingsPane::Browser => (icons::svg(AppIcon::Globe), |state, cols, kp| {
            let mut rows = browser::browser_rows(state, cols, kp);
            rows.extend(browser::computer_use_rows(state, cols, kp));
            rows
        }),
        SettingsPane::Remote => (icons::svg(AppIcon::Workflow), remote::remote_rows),
        SettingsPane::Mobile => (SMARTPHONE, mobile::mobile_rows),
        SettingsPane::Advanced => (icons::svg(AppIcon::Wrench), |state, cols, kp| {
            let mut rows = system::advanced_rows(state, cols, kp);
            rows.extend(experimental::experimental_rows(state, cols, kp));
            rows
        }),
        SettingsPane::About => (INFO, about::about_rows),
    };
    SettingsView { icon, rows }
}

/// What a full page draws. Pages that lay themselves out in the centre slot have no body here.
pub(in crate::view) struct PageView {
    /// The rail button that stands for the page: its slot in the rail's optional buttons
    /// (`None` is always shown) and its key.
    pub(in crate::view) rail: Option<(Option<usize>, &'static str)>,
    /// How far the body's first row already sits below the header.
    pub(in crate::view) top_offset: f32,
    /// A heading other than the page's title.
    pub(in crate::view) heading: fn(&State) -> Option<String>,
    /// The scrolled body and its height at the given content width.
    pub(in crate::view) body: Option<PageBody>,
}

impl PageView {
    fn hosted(top_offset: f32, body: PageBody) -> Self {
        Self {
            rail: None,
            top_offset,
            heading: |_| None,
            body: Some(body),
        }
    }

    /// A page that lays itself out.
    fn own_layout(rail: Option<(Option<usize>, &'static str)>) -> Self {
        Self {
            rail,
            top_offset: 0.0,
            heading: |_| None,
            body: None,
        }
    }
}

pub(in crate::view) fn page_view(kind: PageKind) -> PageView {
    use crate::view::{
        artifacts, automations, dashboard, evidence, history, mobile as phone,
        orchestration as graphs, plugin_page, skills, stats,
    };
    match kind {
        PageKind::Stats => PageView::hosted(4.0, stats::stats_body),
        PageKind::History => PageView::hosted(2.0, history::history_body),
        PageKind::Artifacts => PageView {
            rail: Some((Some(2), "rail.artifacts")),
            ..PageView::hosted(4.0, artifacts::artifacts_body)
        },
        PageKind::Skills => PageView {
            rail: Some((Some(3), "rail.skills")),
            ..PageView::hosted(3.0, skills::skills_body)
        },
        PageKind::Automations => PageView {
            rail: Some((Some(1), "rail.automations")),
            heading: |_| Some(tr("automations.title")),
            ..PageView::hosted(0.0, automations::automations_body)
        },
        PageKind::Dashboard => PageView {
            heading: |_| Some(tr("dashboard.title")),
            ..PageView::hosted(12.0, dashboard::dashboard_body)
        },
        PageKind::Orchestration => PageView {
            heading: |_| Some(tr("orchestration.title")),
            ..PageView::hosted(0.0, graphs::orchestration_body)
        },
        PageKind::Mobile => PageView {
            rail: Some((Some(5), "rail.mobile")),
            heading: |_| Some(tr("settings_a.mobile_page.page_title")),
            ..PageView::hosted(0.0, phone::mobile_body)
        },
        PageKind::Plugin => PageView {
            heading: |state| state.plugin_surface_view().map(|view| view.title),
            ..PageView::hosted(0.0, plugin_page::plugin_body)
        },
        PageKind::Evidence => PageView::hosted(4.0, evidence::evidence_body),
        PageKind::Inbox => PageView::own_layout(Some((None, "rail.inbox"))),
        PageKind::Tasks => PageView::own_layout(Some((Some(0), "rail.tasks"))),
        // The rail picks the button for Settings from the open pane.
        PageKind::Settings => PageView::own_layout(None),
    }
}

/// What a tab of the right inspector draws, below the header and its hairline.
pub(in crate::view) struct InspectorView {
    /// The tab's pill in the activity bar.
    pub(in crate::view) icon: AppIcon,
    /// The glyph of the menu row that opens the tab.
    pub(in crate::view) menu_icon: &'static LazyLock<String>,
    /// A row between the header and the body.
    pub(in crate::view) subheader: Option<fn(&State, f32) -> El>,
    /// Height taken above the body: header, hairline and subheader.
    pub(in crate::view) header_h: f32,
    /// The body, given the inspector's width and the height left for it.
    pub(in crate::view) body: fn(&State, f32, f32) -> El,
}

/// Height of the header and its hairline.
const INSPECTOR_HEADER_H: f32 = CONTROL_LARGE;

impl InspectorView {
    fn new(
        icon: AppIcon,
        menu_icon: &'static LazyLock<String>,
        body: fn(&State, f32, f32) -> El,
    ) -> Self {
        Self {
            icon,
            menu_icon,
            subheader: None,
            header_h: INSPECTOR_HEADER_H,
            body,
        }
    }
}

pub(in crate::view) fn inspector_view(tab: InspectorTab) -> InspectorView {
    use crate::view::inspector::{
        agent_sessions, files, notes, search, source_control, test_explorer,
    };
    match tab {
        InspectorTab::Files => InspectorView {
            subheader: Some(files::inspector_path_row),
            header_h: 64.0,
            ..InspectorView::new(
                AppIcon::Files,
                &menu_icons::FILES,
                files::inspector_files_body,
            )
        },
        InspectorTab::Agents => InspectorView::new(
            AppIcon::History,
            &menu_icons::HISTORY,
            agent_sessions::inspector_sessions_body,
        ),
        InspectorTab::SourceControl => InspectorView::new(
            AppIcon::GitBranch,
            &menu_icons::GIT_BRANCH,
            source_control::inspector_source_control,
        ),
        InspectorTab::Search => InspectorView::new(
            AppIcon::Search,
            &menu_icons::SEARCH,
            search::inspector_search_body,
        ),
        InspectorTab::Notes => InspectorView::new(
            AppIcon::FileText,
            &menu_icons::FILE_TEXT,
            notes::inspector_notes_body,
        ),
        InspectorTab::Tests => InspectorView::new(
            AppIcon::CircleCheck,
            &menu_icons::CIRCLE_CHECK,
            test_explorer::inspector_tests_body,
        ),
        InspectorTab::Plugins => InspectorView::new(
            AppIcon::Plug,
            &menu_icons::PLUG,
            crate::view::plugin_page::plugin_dock_body,
        ),
    }
}
