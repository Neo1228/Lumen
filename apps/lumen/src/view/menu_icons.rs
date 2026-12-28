//! The 15 px leading glyph of a menu row (`menu-item.ts` `ROW_ICON`: `size-[15px]`, stroke 1.5,
//! muted foreground). The menu model carries actions, not icons, so the glyph is chosen from the
//! action the way `shortcut_hint` chooses a key chord; every action has one so labels of one menu
//! start at the same x.

use std::sync::LazyLock;

use crate::icons::{self, AppIcon};
use crate::state::{
    EditorMenuAction, InspectorTab, MenuAction, Pick, RowOp, ScmCommitOp, ScmRowOp, State,
    TabAction, TerminalAction,
};
use crate::view::app_glyphs::open_in_glyph;

/// The glyph at stroke width 1.5 (`[&_svg]:stroke-[1.5]`): the asset set draws 2px strokes on the
/// 24px grid, so each glyph is rewritten once and then kept by its static.
fn thin(svg: &str) -> String {
    svg.replace("stroke-width=\"2\"", "stroke-width=\"1.5\"")
}

macro_rules! glyphs {
    ($($id:ident => $svg:expr),* $(,)?) => {
        $(static $id: LazyLock<String> = LazyLock::new(|| thin($svg));)*
    };
}

macro_rules! lucide {
    ($name:literal) => {
        include_str!(concat!("../../../../assets/icons/", $name, ".svg"))
    };
}

glyphs! {
    TRASH => lucide!("trash-2"),
    CHAT_SQUARE => lucide!("message-square"),
    MOON => lucide!("moon"),
    BELL => lucide!("bell"),
    BELL_OFF => lucide!("bell-off"),
    BELL_MINUS => lucide!("bell-minus"),
    GIT_FORK => lucide!("git-fork"),
    CLOCK => lucide!("clock"),
    CROSSHAIR => crate::view::shell::nav_icons::CROSSHAIR,
    CHART => crate::view::shell::nav_icons::CHART_COLUMNS,
    CIRCLE_DASHED => lucide!("circle-dashed"),
    CIRCLE_DOT => lucide!("circle-dot"),
    CIRCLE_CHECK => lucide!("circle-check"),
    GIT_PULL_REQUEST => lucide!("git-pull-request"),
    PIN => lucide!("pin"),
    PLAY => lucide!("play"),
    PENCIL => lucide!("pencil"),
    COPY => lucide!("copy"),
    FILES => lucide!("files"),
    FILE => lucide!("file"),
    FOLDER_OPEN => lucide!("folder-open"),
    FOLDER_PLUS => lucide!("folder-plus"),
    FILE_PLUS => lucide!("file-plus"),
    EXTERNAL => lucide!("square-arrow-out-up-right"),
    ARCHIVE => lucide!("archive"),
    ARROW_UP_RIGHT => lucide!("arrow-up-right"),
    ARROW_UP => lucide!("arrow-up"),
    ARROW_DOWN => lucide!("arrow-down"),
    UNDO => lucide!("undo-2"),
    REDO => lucide!("redo-2"),
    CLOSE => lucide!("x"),
    COLUMNS => lucide!("columns-2"),
    ROWS => lucide!("rows-2"),
    TERMINAL => lucide!("square-terminal"),
    EYE => lucide!("eye"),
    PASTE => lucide!("clipboard-paste"),
    SELECT_ALL => lucide!("text-select"),
    RESTART => lucide!("rotate-ccw"),
    ERASER => lucide!("eraser"),
    RENAME_FIELD => lucide!("text-cursor-input"),
    MAIL_OPEN => lucide!("mail-open"),
    LINK => lucide!("link"),
    COLLAPSE => lucide!("list-collapse"),
    FORK => lucide!("git-fork"),
    GLOBE => lucide!("globe"),
    SEARCH => lucide!("search"),
    HISTORY => lucide!("history"),
    GIT_BRANCH => icons::svg(AppIcon::GitBranch),
    FILE_TEXT => icons::svg(AppIcon::FileText),
    PLUG => icons::svg(AppIcon::Plug),
    CHECKS => lucide!("check-check"),
    PLUS => lucide!("plus"),
    MINUS => lucide!("minus"),
    REPLY => lucide!("reply"),
    ARROW_LEFT => icons::svg(AppIcon::ArrowLeft),
    ARROW_RIGHT => icons::svg(AppIcon::ArrowRight),
    LIST_CHECKS => icons::svg(AppIcon::ListChecks),
    BLANK => r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"></svg>"#,
    BOT => icons::svg(AppIcon::Bot),
    SIDEBAR => icons::svg(AppIcon::SidebarToggle),
    PANEL_RIGHT => icons::svg(AppIcon::PanelRight),
    SETTINGS => icons::svg(AppIcon::Settings),
}

/// Glyph SVG for a row's action.
pub(super) fn action_icon(state: &State, action: &MenuAction) -> &'static str {
    match action {
        // Bell rows show the state they switch to: a read-pending card offers BellOff, a muted
        // one offers the plain bell back.
        MenuAction::ToggleWorkspaceUnread(path) => {
            if workspace_flag(state, path, |row| row.unread) {
                BELL_OFF.as_str()
            } else {
                BELL.as_str()
            }
        }
        MenuAction::ToggleWorkspaceMute(path) => {
            if workspace_flag(state, path, |row| row.muted) {
                BELL.as_str()
            } else {
                BELL_MINUS.as_str()
            }
        }
        MenuAction::OpenIn { app, .. } | MenuAction::OpenWorkspaceIn { app, .. } => {
            open_in_glyph(app)
        }
        _ => glyph(action).as_str(),
    }
}

fn workspace_flag(
    state: &State,
    path: &str,
    flag: impl Fn(&crate::state::WorkspaceRowView) -> bool,
) -> bool {
    state
        .workspace_list_view()
        .groups
        .iter()
        .flat_map(|group| group.rows.iter())
        .find(|row| row.path == path)
        .is_some_and(flag)
}

fn glyph(action: &MenuAction) -> &'static LazyLock<String> {
    match action {
        MenuAction::OpenSubmenu => &FOLDER_OPEN,
        MenuAction::OpenSession(_) | MenuAction::OpenInboxEntry(_) => &ARROW_UP_RIGHT,
        MenuAction::CopySessionPath(_)
        | MenuAction::CopySessionTitle(_)
        | MenuAction::CopyPath(_)
        | MenuAction::CopyFileToClipboard(_)
        | MenuAction::CopyRelativePath(_)
        | MenuAction::CopyWorkspacePath(_)
        | MenuAction::CopyWorkspaceName(_)
        | MenuAction::CopyWorkspaceBranch(_)
        | MenuAction::CopyMessage(_)
        | MenuAction::CopyTerminalOutput => &COPY,
        MenuAction::ResetFloatingTerminalLayout => &RESTART,
        MenuAction::HideFloatingTerminal => &PANEL_RIGHT,
        MenuAction::ToggleSessionRead(_) => &BELL,
        MenuAction::ToggleInboxRead(_) => &MAIL_OPEN,
        MenuAction::ForkSession(_) | MenuAction::ForkFromMessage(_) => &FORK,
        MenuAction::RenameSession(_)
        | MenuAction::RenamePath(_)
        | MenuAction::RenameWorkspace(_)
        | MenuAction::RenameNote(_)
        | MenuAction::EditWorkspaceDetails(_) => &PENCIL,
        MenuAction::ToggleWorkspacePin(_) => &PIN,
        MenuAction::ToggleWorkspaceRun(_) => &PLAY,
        MenuAction::ToggleWorkspaceUnread(_) => &BELL,
        MenuAction::ToggleWorkspaceMute(_) => &BELL_OFF,
        MenuAction::SetWorkspaceStatus { status, .. } => match status.as_str() {
            "todo" => &CIRCLE_DASHED,
            "in-progress" => &CIRCLE_DOT,
            "in-review" => &GIT_PULL_REQUEST,
            "done" => &CIRCLE_CHECK,
            _ => &LIST_CHECKS,
        },
        MenuAction::SetSelectionStatus(_) => &LIST_CHECKS,
        MenuAction::RemoveSelection => &TRASH,
        MenuAction::ClearSelection => &CLOSE,
        MenuAction::OpenStatusSubmenu => &LIST_CHECKS,
        MenuAction::OpenOpenInSubmenu => &EXTERNAL,
        MenuAction::OpenCopySubmenu => &COPY,
        MenuAction::OpenLineageSubmenu => &GIT_FORK,
        MenuAction::ToggleWorkspaceGroup(_) => &COLLAPSE,
        MenuAction::SetWorkspaceParent { .. } => &GIT_FORK,
        MenuAction::NewChildWorkspace(_)
        | MenuAction::NewWorkspaceInProject(_)
        | MenuAction::AddProject => &FOLDER_PLUS,
        MenuAction::OpenParentWorkspace(_) => &ARROW_UP_RIGHT,
        MenuAction::RestoreProject(_) => &UNDO,
        MenuAction::ToggleChildWorkspaces => &EYE,
        MenuAction::MoveProject { delta, .. } => {
            if *delta < 0 {
                &ARROW_UP
            } else {
                &ARROW_DOWN
            }
        }
        MenuAction::RemoveProject(_) => &TRASH,
        MenuAction::HideTitlebarAppName => &EYE,
        MenuAction::OpenAutomations => &CLOCK,
        MenuAction::OpenArtifacts => &FILES,
        MenuAction::OpenSkills => &LIST_CHECKS,
        MenuAction::OpenPlugins => &LIST_CHECKS,
        MenuAction::OpenMobile => &GLOBE,
        MenuAction::RevealCurrentWorkspace => &CROSSHAIR,
        MenuAction::ToggleUsagePanel => &CHART,
        MenuAction::DeleteSession(_)
        | MenuAction::DeletePath { .. }
        | MenuAction::DeleteTargets { .. }
        | MenuAction::RemoveWorkspace(_)
        | MenuAction::RemoveWorkspaceNested(_) => &TRASH,
        MenuAction::DuplicateFile(_) => &FILES,
        MenuAction::NewFile(_) => &FILE_PLUS,
        MenuAction::NewFolder(_) | MenuAction::NewWorkspace | MenuAction::FindInFolder(_) => {
            &FOLDER_PLUS
        }
        MenuAction::OpenInTerminal(_)
        | MenuAction::OpenWorkspaceTerminal(_)
        | MenuAction::OpenTerminalTab => &TERMINAL,
        MenuAction::ViewFile(_) => &FILE,
        MenuAction::OpenMarkdownPreview(_)
        | MenuAction::ToggleFileDotfiles
        | MenuAction::ToggleFileIgnored => &EYE,
        MenuAction::ScmRow { op, .. } => match op {
            ScmRowOp::View => &EYE,
            ScmRowOp::OpenFile => &ARROW_UP_RIGHT,
            ScmRowOp::Stage => &PLUS,
            ScmRowOp::Unstage => &MINUS,
            ScmRowOp::Discard => &UNDO,
            ScmRowOp::CopyPath | ScmRowOp::CopyRelativePath => &COPY,
            ScmRowOp::Reveal => &FOLDER_OPEN,
            ScmRowOp::KeepFile => &PLUS,
            ScmRowOp::KeepDeletion => &TRASH,
            ScmRowOp::AddToGitignore => &MINUS,
            ScmRowOp::UpdateSubmodule => &RESTART,
        },
        MenuAction::ScmCommit { op, .. } => match op {
            ScmCommitOp::CopyHash | ScmCommitOp::CopyMessage => &COPY,
            ScmCommitOp::OpenRemote => &GLOBE,
            ScmCommitOp::Explain => &BOT,
            ScmCommitOp::CreateBranch | ScmCommitOp::Merge | ScmCommitOp::Rebase => &GIT_FORK,
        },
        MenuAction::CollapseFolder(_) => &COLLAPSE,
        MenuAction::RevealInFileManager(_) => &EXTERNAL,
        MenuAction::OpenWorkspace(_) => &FOLDER_OPEN,
        MenuAction::OpenDashboardCard(_) => &FOLDER_OPEN,
        MenuAction::Row(_, op) => match op {
            RowOp::Open => &ARROW_UP_RIGHT,
            RowOp::Fork => &FORK,
            RowOp::Rename | RowOp::Edit => &PENCIL,
            RowOp::Export | RowOp::Share => &EXTERNAL,
            RowOp::CopyTitle => &COPY,
            RowOp::Reveal => &FOLDER_OPEN,
            RowOp::Toggle => &EYE,
            RowOp::RunNow | RowOp::RunPrompt => &PLAY,
            RowOp::Sleep => &BELL_OFF,
            RowOp::Remove => &TRASH,
        },
        MenuAction::Pick(pick) => match pick {
            Pick::NewSkill(_) => &FILE_PLUS,
            Pick::InstallSkill => &EXTERNAL,
            // A set of choices: the check mark says which one is on. The slot stays empty so
            // the labels keep the menu's left edge without one glyph repeated down the list.
            _ => &BLANK,
        },
        MenuAction::OpenIn { .. } | MenuAction::OpenWorkspaceIn { .. } => &EXTERNAL,
        MenuAction::UndoFileOp | MenuAction::RewindToMessage(_) => &UNDO,
        MenuAction::RedoFileOp => &REDO,
        MenuAction::CloseTab(_)
        | MenuAction::CloseGroupTab { .. }
        | MenuAction::CloseDockGroup(_)
        | MenuAction::CloseEditorTab(_)
        | MenuAction::CloseOtherEditorTabs(_)
        | MenuAction::DismissInboxEntry(_) => &CLOSE,
        MenuAction::TogglePinEditorTab(_) => &PIN,
        MenuAction::ReopenClosedEditorTab => &UNDO,
        MenuAction::SplitTab { axis, .. } => match axis {
            lumen_core::dock::SplitAxis::Horizontal => &COLUMNS,
            lumen_core::dock::SplitAxis::Vertical => &ROWS,
        },
        MenuAction::SplitWithTerminal => &COLUMNS,
        MenuAction::MoveTabToPrimary(_) => &ARROW_UP_RIGHT,
        MenuAction::Tab(tab) => match tab {
            TabAction::Pin { .. } => &PIN,
            TabAction::Rename { .. } => &RENAME_FIELD,
            TabAction::Move { delta, .. } => {
                if *delta < 0 {
                    &ARROW_LEFT
                } else {
                    &ARROW_RIGHT
                }
            }
            TabAction::Reopen => &UNDO,
            TabAction::SetColor { .. } => &CIRCLE_DOT,
            TabAction::CopyId { .. } => &COPY,
            _ => &CLOSE,
        },
        MenuAction::ToggleWorkspaceSleep(_) | MenuAction::SleepWorkspaceNested(_) => &MOON,
        MenuAction::ToggleWorkspaceArchive(_) => &ARCHIVE,
        MenuAction::NewSession => &PLUS,
        MenuAction::OpenBrowserPanel => &GLOBE,
        MenuAction::OpenTasks => &LIST_CHECKS,
        MenuAction::OpenAgentCatalog => &BOT,
        MenuAction::ToggleSidebar => &SIDEBAR,
        MenuAction::ToggleInspector => &PANEL_RIGHT,
        MenuAction::ShowInspectorTab(tab) => match tab {
            InspectorTab::Files => &FILES,
            InspectorTab::Agents => &HISTORY,
            InspectorTab::SourceControl => &GIT_BRANCH,
            InspectorTab::Search => &SEARCH,
            InspectorTab::Notes => &FILE_TEXT,
            InspectorTab::Plugins => &PLUG,
        },
        MenuAction::ShowInspectorChecks => &LIST_CHECKS,
        MenuAction::OpenSettings => &SETTINGS,
        MenuAction::OpenSetupGuide => &LIST_CHECKS,
        MenuAction::MoveDashboardCard { .. } => &ARROW_RIGHT,
        MenuAction::ResetDashboardCard(_) => &UNDO,
        MenuAction::ShowOnboarding => &LIST_CHECKS,
        MenuAction::OpenShortcutsSheet => &SETTINGS,
        MenuAction::OpenHelp => &FOLDER_OPEN,
        MenuAction::ToggleRailTasks
        | MenuAction::ToggleRailAutomations
        | MenuAction::ToggleRailArtifacts
        | MenuAction::ToggleRailSkills
        | MenuAction::ToggleRailPlugins
        | MenuAction::ToggleRailMobile
        | MenuAction::ToggleRailAutoHide => &LIST_CHECKS,
        MenuAction::ReplyToMessage(_) => &REPLY,
        MenuAction::QuoteChatSelection | MenuAction::AddSelectionToChat { .. } => &CHAT_SQUARE,
        MenuAction::ContinueInTerminal(_) => &TERMINAL,
        MenuAction::RestartTerminal => &RESTART,
        MenuAction::Browser(action) => {
            use crate::state::BrowserMenuAction as B;
            match action {
                B::Back => &ARROW_LEFT,
                B::Forward => &ARROW_RIGHT,
                B::Reload => &RESTART,
                B::Cut => &TRASH,
                B::CopySelection(_) | B::CopyLink(_) | B::CopyImageAddress(_) | B::CopyPageUrl => {
                    &COPY
                }
                B::Paste => &PASTE,
                B::SelectAll => &SELECT_ALL,
                B::OpenLink(_) | B::OpenLinkExternal(_) | B::OpenImage(_) => &EXTERNAL,
            }
        }
        MenuAction::Terminal(action) => match action {
            TerminalAction::Copy | TerminalAction::CopyLink(_) | TerminalAction::CopyLastOutput => {
                &COPY
            }
            TerminalAction::Paste => &PASTE,
            TerminalAction::AddToChat => &CHAT_SQUARE,
            TerminalAction::SelectAll => &SELECT_ALL,
            TerminalAction::OpenLink(_) => &EXTERNAL,
            TerminalAction::Find => &SEARCH,
            TerminalAction::Clear | TerminalAction::Reset => &ERASER,
            TerminalAction::SetTitle | TerminalAction::ClearTitle => &RENAME_FIELD,
            TerminalAction::CopyTerminalId
            | TerminalAction::CopyPaneId
            | TerminalAction::CopySessionId => &COPY,
            TerminalAction::ForkAgentSession => &FORK,
            TerminalAction::ContinueInChat => &CHAT_SQUARE,
            TerminalAction::History => &HISTORY,
            TerminalAction::ToggleBroadcast => &LINK,
            TerminalAction::EqualizePanes | TerminalAction::ToggleExpandPane => &COLUMNS,
            TerminalAction::SplitRight => &COLUMNS,
            TerminalAction::SplitDown => &ROWS,
            TerminalAction::ToggleFloating => &PANEL_RIGHT,
            TerminalAction::QuickCommands => &TERMINAL,
        },
        MenuAction::MarkAllInboxRead => &CHECKS,
        MenuAction::PluginTerminal { .. } => &TERMINAL,
        MenuAction::PluginCommand { .. } => &ARROW_UP_RIGHT,
        MenuAction::Editor(action) | MenuAction::TextField(action) => match action {
            EditorMenuAction::Cut => &TRASH,
            EditorMenuAction::Copy => &COPY,
            EditorMenuAction::Paste => &PASTE,
            EditorMenuAction::SelectAll => &SELECT_ALL,
            EditorMenuAction::Format => &PENCIL,
            EditorMenuAction::Find => &SEARCH,
            EditorMenuAction::GoToDefinition => &ARROW_UP_RIGHT,
            EditorMenuAction::CopyRemoteUrl => &COPY,
            EditorMenuAction::CommandPalette => &SETTINGS,
        },
    }
}
