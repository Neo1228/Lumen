//! Lucide icon assets for the Lumen UI.
//!
//! Icon SVGs are unmodified originals from lucide-static 0.577.0
//! (<https://unpkg.com/lucide-static@0.577.0/>), licensed under the ISC License.
//! See `assets/icons/LICENSE` for full license text.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

type StrokeCacheKey = (usize, usize, u32);
type StrokeCache = Mutex<HashMap<StrokeCacheKey, &'static str>>;

/// Cache of stroke-width-rewritten SVG sources, keyed by the original static slice and weight.
fn stroke_cache() -> &'static StrokeCache {
    static CACHE: OnceLock<StrokeCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Return `icon` with its root `stroke-width="2"` rewritten to `width` (1.75 for the app rail,
/// 2.25/3 for the few thicker reference glyphs). Results are interned by source pointer and width.
pub(crate) fn stroke_width(icon: &'static str, width: f32) -> &'static str {
    if !icon.contains("stroke-width=\"2\"") {
        return icon;
    }
    let key = (
        icon.as_ptr() as usize,
        icon.len(),
        (width * 100.0).round().clamp(0.0, 1000.0) as u32,
    );
    if let Ok(cache) = stroke_cache().lock()
        && let Some(hit) = cache.get(&key)
    {
        return hit;
    }
    let mut text = icon.replacen(
        "stroke-width=\"2\"",
        &format!("stroke-width=\"{width}\""),
        1,
    );
    if text == icon {
        return icon;
    }
    let leaked: &'static str = Box::leak(std::mem::take(&mut text).into_boxed_str());
    if let Ok(mut cache) = stroke_cache().lock() {
        cache.entry(key).or_insert(leaked);
    }
    leaked
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum AppIcon {
    Workspaces,
    Inbox,
    Terminal,
    Split,
    SplitRight,
    SplitDown,
    PanelTopLeft,
    More,
    Play,
    Settings,
    SidebarToggle,
    Plus,
    Close,
    Search,
    ChevronDown,
    ChevronsUpDown,
    ChevronRight,
    ChevronLeft,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    Check,
    CheckCheck,
    Copy,
    Folder,
    FolderOpen,
    File,
    FileText,
    FileCode,
    FilePen,
    Pause,
    Trash,
    CornerDownLeft,
    EyeOff,
    Goal,
    FilePlus,
    FolderGit,
    Refresh,
    Stop,
    PanelRight,
    CircleDot,
    CircleAlert,
    MessageSquare,
    LayoutPanelLeft,
    Minus,
    Maximize,
    Brain,
    Wrench,
    Eye,
    Globe,
    Plug,
    Bot,
    ListChecks,
    SquareTerminal,
    MessageCircleQuestion,
    Pencil,
    Sparkles,
    Ellipsis,
    Github,
    Gitlab,
    WrapText,
    MarkUnread,
    ShieldQuestion,
    Reply,
    History,
    GitFork,
    Files,
    Server,
    GitBranch,
    Workflow,
    ArrowRightLeft,
    LayoutGrid,
    CodeXml,
    Rocket,
    MessagesSquare,
    UserRound,
    Link,
    GitCommit,
    GitCompareArrows,
    Pin,
    #[allow(dead_code, reason = "kept for symmetry with the other chevron glyphs")]
    ChevronUp,
    ListEnd,
    CornerDownRight,
    CircleCheck,
    Info,
    TriangleAlert,
    OctagonX,
    Loader,
    Share,
    Siren,
    Ghost,
    Cat,
    Star,
    StarFilled,
}

/// Sidebar-toggle icon (16px viewBox): 13x9 rounded
/// frame with a filled leading slab; drawn at 15x11 logical px.
const SIDEBAR_TOGGLE_LEFT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none"><rect x="1.5" y="3.5" width="13" height="9" rx="2.2" stroke="currentColor" stroke-width="1.4"/><path d="M3.7 3.5H6V12.5H3.7A2.2 2.2 0 0 1 1.5 10.3V5.7A2.2 2.2 0 0 1 3.7 3.5Z" fill="currentColor"/></svg>"#;

/// Same component with `side="right"`.
const SIDEBAR_TOGGLE_RIGHT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none"><rect x="1.5" y="3.5" width="13" height="9" rx="2.2" stroke="currentColor" stroke-width="1.4"/><path d="M12.3 3.5H10V12.5H12.3A2.2 2.2 0 0 0 14.5 10.3V5.7A2.2 2.2 0 0 0 12.3 3.5Z" fill="currentColor"/></svg>"#;

/// lucide `brain` (the glyph `NativeChatToolRunIcon iconName="brain"` draws on reasoning rows).
const BRAIN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 18V5"/><path d="M15 13a4.17 4.17 0 0 1-3-4 4.17 4.17 0 0 1-3 4"/><path d="M17.598 6.5A3 3 0 1 0 12 5a3 3 0 1 0-5.598 1.5"/><path d="M17.997 5.125a4 4 0 0 1 2.526 5.77"/><path d="M18 18a4 4 0 0 0 2-7.464"/><path d="M19.967 17.483A4 4 0 1 1 12 18a4 4 0 1 1-7.967-.517"/><path d="M6 18a4 4 0 0 1-2-7.464"/><path d="M6.003 5.125a4 4 0 0 0-2.526 5.77"/></svg>"#;

/// lucide `chevron-up`, `list-end` and `corner-down-right` (queue tray glyphs).
const CHEVRON_UP: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m18 15-6-6-6 6"/></svg>"#;
const LIST_END: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M16 12H3"/><path d="M16 18H3"/><path d="M10 6H3"/><path d="M21 6v8a3 3 0 0 1-3 3h-5"/><path d="m16 14-3 3 3 3"/></svg>"#;
/// lucide `siren` (notification rows).
const SIREN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M7 18v-6a5 5 0 1 1 10 0v6"/><path d="M5 21a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-1a2 2 0 0 0-2-2H7a2 2 0 0 0-2 2v1z"/><path d="M21 12h1"/><path d="M18.5 4.5 18 5"/><path d="M2 12h1"/><path d="M12 2v1"/><path d="m4.929 4.929.707.707"/><path d="M12 12v6"/></svg>"#;
/// lucide `ghost` (Ghostty import action tile) and `cat` (Kitty import action tile).
const GHOST: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 10h.01"/><path d="M15 10h.01"/><path d="M12 2a8 8 0 0 0-8 8v12l3-3 2.5 2.5L12 19l2.5 2.5L17 19l3 3V10a8 8 0 0 0-8-8z"/></svg>"#;
const CAT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 5c.67 0 1.35.09 2 .26 1.78-2 5.03-2.84 6.42-2.26 1.4.58-.42 7-.42 7 .57 1.07 1 2.24 1 3.44C21 17.9 16.97 21 12 21s-9-3-9-7.56c0-1.25.5-2.4 1-3.44 0 0-1.89-6.42-.5-7 1.39-.58 4.72.23 6.5 2.23A9.04 9.04 0 0 1 12 5Z"/><path d="M8 14v.5"/><path d="M16 14v.5"/><path d="M11.25 16.25h1.5L12 17l-.75-.75Z"/></svg>"#;
/// lucide `star` with a solid body (a saved bookmark).
const STAR_FILLED: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11.525 2.295a.53.53 0 0 1 .95 0l2.31 4.679a2.123 2.123 0 0 0 1.595 1.16l5.166.756a.53.53 0 0 1 .294.904l-3.736 3.638a2.123 2.123 0 0 0-.611 1.878l.882 5.14a.53.53 0 0 1-.771.56l-4.618-2.428a2.122 2.122 0 0 0-1.973 0L6.396 21.01a.53.53 0 0 1-.77-.56l.881-5.139a2.122 2.122 0 0 0-.611-1.879L2.16 9.795a.53.53 0 0 1 .294-.906l5.165-.755a2.122 2.122 0 0 0 1.597-1.16z"/></svg>"#;
const OCTAGON_X: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 2H9a1 1 0 0 0-.71.29l-6 6a1 1 0 0 0 0 1.42l6 6a1 1 0 0 0 .71.29h6a1 1 0 0 0 .71-.29l6-6a1 1 0 0 0 0-1.42l-6-6A1 1 0 0 0 15 2Z"/><path d="m15 9-6 6"/><path d="m9 9 6 6"/></svg>"#;

const PANEL_TOP_LEFT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="7" height="9" x="3" y="3" rx="1"/><rect width="7" height="5" x="14" y="3" rx="1"/><rect width="7" height="9" x="14" y="12" rx="1"/><rect width="7" height="5" x="3" y="16" rx="1"/></svg>"#;

const CORNER_DOWN_RIGHT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="15 10 20 15 15 20"/><path d="M4 4v7a4 4 0 0 0 4 4h12"/></svg>"#;

/// Unread marker: a rounded square with an unread ring at its
/// top-right corner on lucide's 24px grid and 2px stroke.
const MARK_UNREAD: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-6"/><circle cx="18" cy="6" r="3"/></svg>"#;

pub(crate) fn svg(icon: AppIcon) -> &'static str {
    match icon {
        AppIcon::Workspaces => include_str!("../../../assets/icons/layout-grid.svg"),
        AppIcon::Inbox => include_str!("../../../assets/icons/bell.svg"),
        AppIcon::Terminal => include_str!("../../../assets/icons/terminal.svg"),
        AppIcon::Split => include_str!("../../../assets/icons/split.svg"),
        AppIcon::SplitRight => include_str!("../../../assets/icons/square-split-horizontal.svg"),
        AppIcon::SplitDown => include_str!("../../../assets/icons/rows-2.svg"),
        AppIcon::PanelTopLeft => PANEL_TOP_LEFT,
        AppIcon::More => include_str!("../../../assets/icons/ellipsis.svg"),
        AppIcon::Play => include_str!("../../../assets/icons/play.svg"),
        AppIcon::Settings => include_str!("../../../assets/icons/settings.svg"),
        AppIcon::SidebarToggle => SIDEBAR_TOGGLE_LEFT,
        AppIcon::Plus => include_str!("../../../assets/icons/plus.svg"),
        AppIcon::Close => include_str!("../../../assets/icons/x.svg"),
        AppIcon::Search => include_str!("../../../assets/icons/search.svg"),
        AppIcon::ChevronDown => include_str!("../../../assets/icons/chevron-down.svg"),
        AppIcon::ChevronsUpDown => include_str!("../../../assets/icons/chevrons-up-down.svg"),
        AppIcon::ChevronRight => include_str!("../../../assets/icons/chevron-right.svg"),
        AppIcon::ChevronLeft => include_str!("../../../assets/icons/chevron-left.svg"),
        AppIcon::ArrowDown => include_str!("../../../assets/icons/arrow-down.svg"),
        AppIcon::ArrowUp => include_str!("../../../assets/icons/arrow-up.svg"),
        AppIcon::ArrowLeft => include_str!("../../../assets/icons/arrow-left.svg"),
        AppIcon::ArrowRight => include_str!("../../../assets/icons/arrow-right.svg"),
        AppIcon::Check => include_str!("../../../assets/icons/check.svg"),
        AppIcon::CheckCheck => include_str!("../../../assets/icons/check-check.svg"),
        AppIcon::Copy => include_str!("../../../assets/icons/copy.svg"),
        AppIcon::Folder => include_str!("../../../assets/icons/folder.svg"),
        AppIcon::FolderOpen => include_str!("../../../assets/icons/folder-open.svg"),
        AppIcon::File => include_str!("../../../assets/icons/file.svg"),
        AppIcon::FileText => include_str!("../../../assets/icons/file-text.svg"),
        AppIcon::FileCode => include_str!("../../../assets/icons/file-code.svg"),
        AppIcon::FilePen => include_str!("../../../assets/icons/file-pen.svg"),
        AppIcon::Pause => include_str!("../../../assets/icons/pause.svg"),
        AppIcon::Trash => include_str!("../../../assets/icons/trash-2.svg"),
        AppIcon::CornerDownLeft => include_str!("../../../assets/icons/corner-down-left.svg"),
        AppIcon::EyeOff => include_str!("../../../assets/icons/eye-off.svg"),
        AppIcon::Goal => include_str!("../../../assets/icons/goal.svg"),
        AppIcon::FilePlus => include_str!("../../../assets/icons/file-plus.svg"),
        AppIcon::FolderGit => include_str!("../../../assets/icons/folder-git-2.svg"),
        AppIcon::Refresh => include_str!("../../../assets/icons/refresh-cw.svg"),
        AppIcon::Stop => include_str!("../../../assets/icons/square.svg"),
        AppIcon::PanelRight => SIDEBAR_TOGGLE_RIGHT,
        AppIcon::CircleDot => include_str!("../../../assets/icons/circle-dot.svg"),
        AppIcon::CircleAlert => include_str!("../../../assets/icons/circle-alert.svg"),
        AppIcon::MessageSquare => include_str!("../../../assets/icons/message-square.svg"),
        AppIcon::LayoutPanelLeft => include_str!("../../../assets/icons/panel-left-open.svg"),
        AppIcon::Minus => include_str!("../../../assets/icons/minus.svg"),
        AppIcon::Maximize => include_str!("../../../assets/icons/maximize.svg"),
        AppIcon::Brain => BRAIN,
        AppIcon::Wrench => include_str!("../../../assets/icons/wrench.svg"),
        AppIcon::Eye => include_str!("../../../assets/icons/eye.svg"),
        AppIcon::Globe => include_str!("../../../assets/icons/globe.svg"),
        AppIcon::Plug => include_str!("../../../assets/icons/plug.svg"),
        AppIcon::Bot => include_str!("../../../assets/icons/bot.svg"),
        AppIcon::ListChecks => include_str!("../../../assets/icons/list-checks.svg"),
        AppIcon::SquareTerminal => include_str!("../../../assets/icons/square-terminal.svg"),
        AppIcon::MessageCircleQuestion => {
            include_str!("../../../assets/icons/message-circle-question-mark.svg")
        }
        AppIcon::Pencil => include_str!("../../../assets/icons/pencil.svg"),
        AppIcon::Sparkles => include_str!("../../../assets/icons/sparkles.svg"),
        AppIcon::Ellipsis => include_str!("../../../assets/icons/ellipsis.svg"),
        AppIcon::Github => include_str!("../../../assets/icons/github.svg"),
        AppIcon::Gitlab => include_str!("../../../assets/icons/gitlab.svg"),
        AppIcon::WrapText => include_str!("../../../assets/icons/wrap-text.svg"),
        AppIcon::MarkUnread => MARK_UNREAD,
        AppIcon::ShieldQuestion => include_str!("../../../assets/icons/shield-question.svg"),
        AppIcon::Reply => include_str!("../../../assets/icons/reply.svg"),
        AppIcon::History => include_str!("../../../assets/icons/history.svg"),
        AppIcon::GitFork => include_str!("../../../assets/icons/git-fork.svg"),
        AppIcon::Server => include_str!("../../../assets/icons/server.svg"),
        AppIcon::GitBranch => include_str!("../../../assets/icons/git-branch.svg"),
        AppIcon::Workflow => include_str!("../../../assets/icons/workflow.svg"),
        AppIcon::ArrowRightLeft => include_str!("../../../assets/icons/arrow-right-left.svg"),
        AppIcon::LayoutGrid => include_str!("../../../assets/icons/layout-grid.svg"),
        AppIcon::CodeXml => include_str!("../../../assets/icons/code-xml.svg"),
        AppIcon::Rocket => include_str!("../../../assets/icons/rocket.svg"),
        AppIcon::MessagesSquare => include_str!("../../../assets/icons/messages-square.svg"),
        AppIcon::UserRound => include_str!("../../../assets/icons/user-round.svg"),
        AppIcon::Link => include_str!("../../../assets/icons/link.svg"),
        AppIcon::GitCommit => include_str!("../../../assets/icons/git-commit-horizontal.svg"),
        AppIcon::GitCompareArrows => include_str!("../../../assets/icons/git-compare-arrows.svg"),
        AppIcon::Pin => include_str!("../../../assets/icons/pin.svg"),
        AppIcon::Files => include_str!("../../../assets/icons/files.svg"),
        AppIcon::ChevronUp => CHEVRON_UP,
        AppIcon::ListEnd => LIST_END,
        AppIcon::CornerDownRight => CORNER_DOWN_RIGHT,
        AppIcon::CircleCheck => include_str!("../../../assets/icons/circle-check.svg"),
        AppIcon::Info => include_str!("../../../assets/icons/info.svg"),
        AppIcon::TriangleAlert => include_str!("../../../assets/icons/triangle-alert.svg"),
        AppIcon::OctagonX => OCTAGON_X,
        AppIcon::Loader => include_str!("../../../assets/icons/loader-circle.svg"),
        AppIcon::Share => include_str!("../../../assets/icons/link.svg"),
        AppIcon::Siren => SIREN,
        AppIcon::Ghost => GHOST,
        AppIcon::Cat => CAT,
        AppIcon::Star => include_str!("../../../assets/icons/star.svg"),
        AppIcon::StarFilled => STAR_FILLED,
    }
}

/// Category a tool row word names. Lumen's own native tool vocabulary (`replace_in_file`,
/// `search_files`, `file_hash`) maps to a category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ToolCategory {
    Read,
    Search,
    ListFiles,
    /// A shell command.
    Command,
    FileChange,
    WebSearch,
    WebFetch,
    Mcp,
    SubAgent,
    TodoList,
    Other,
}

impl ToolCategory {
    /// `NATIVE_CHAT_TOOL_ICON_NAMES`: eye, search, folder, square-terminal, pencil, globe, plug,
    /// bot, list-checks, wrench.
    pub(crate) fn icon(self) -> AppIcon {
        match self {
            Self::Read => AppIcon::Eye,
            Self::Search => AppIcon::Search,
            Self::ListFiles => AppIcon::Folder,
            Self::Command => AppIcon::SquareTerminal,
            Self::FileChange => AppIcon::Pencil,
            Self::WebSearch | Self::WebFetch => AppIcon::Globe,
            Self::Mcp => AppIcon::Plug,
            Self::SubAgent => AppIcon::Bot,
            Self::TodoList => AppIcon::ListChecks,
            Self::Other => AppIcon::Wrench,
        }
    }
}

/// Classify a tool name like `nativeChatToolCategory`: MCP prefix first, then command names, then
/// the row-word table, then the edit-tool names; anything else is `Other`.
pub(crate) fn tool_category(name: &str) -> ToolCategory {
    let word = name.trim().to_lowercase();
    if word.starts_with("mcp__") {
        return ToolCategory::Mcp;
    }
    match word.as_str() {
        // COMMAND_TOOL_NAMES.
        "bash"
        | "shell"
        | "powershell"
        | "terminal"
        | "execute"
        | "run_command"
        | "run_commands"
        | "run_shell_command"
        | "shell_command"
        | "exec_command"
        | "run_terminal_cmd"
        | "run_terminal_command"
        | "exec"
        | "local_shell" => ToolCategory::Command,
        "read" | "read_file" | "view_file" | "file_hash" => ToolCategory::Read,
        "search" | "grep_search" | "find_by_name" | "grep" | "glob" | "search_files" => {
            ToolCategory::Search
        }
        "list" | "list_dir" | "ls" => ToolCategory::ListFiles,
        "search_web" | "web search" | "websearch" | "web_search" => ToolCategory::WebSearch,
        "read_url_content" | "webfetch" | "web_fetch" => ToolCategory::WebFetch,
        "task" | "agent" | "subagent" => ToolCategory::SubAgent,
        "todo" | "todowrite" | "update_plan" | "update_steps" => ToolCategory::TodoList,
        // CATEGORY_BY_ROW_WORD `diff` plus EDIT_TOOL_NAMES, lowercased.
        "diff"
        | "edit"
        | "multiedit"
        | "write"
        | "str_replace"
        | "apply_patch"
        | "write_to_file"
        | "write_file"
        | "replace_file_content"
        | "multi_replace_file_content"
        | "edit_file"
        | "replace_in_file" => ToolCategory::FileChange,
        _ => ToolCategory::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: &[AppIcon] = &[
        AppIcon::Workspaces,
        AppIcon::Inbox,
        AppIcon::Terminal,
        AppIcon::Split,
        AppIcon::SplitRight,
        AppIcon::SplitDown,
        AppIcon::PanelTopLeft,
        AppIcon::More,
        AppIcon::Play,
        AppIcon::Settings,
        AppIcon::SidebarToggle,
        AppIcon::Plus,
        AppIcon::Close,
        AppIcon::Search,
        AppIcon::ChevronDown,
        AppIcon::ChevronsUpDown,
        AppIcon::ChevronUp,
        AppIcon::ListEnd,
        AppIcon::CornerDownRight,
        AppIcon::ChevronRight,
        AppIcon::ChevronLeft,
        AppIcon::ArrowDown,
        AppIcon::ArrowLeft,
        AppIcon::ArrowRight,
        AppIcon::ArrowUp,
        AppIcon::Check,
        AppIcon::CheckCheck,
        AppIcon::Copy,
        AppIcon::Folder,
        AppIcon::FolderOpen,
        AppIcon::File,
        AppIcon::FileText,
        AppIcon::FileCode,
        AppIcon::FilePen,
        AppIcon::Pause,
        AppIcon::Trash,
        AppIcon::CornerDownLeft,
        AppIcon::EyeOff,
        AppIcon::Goal,
        AppIcon::Refresh,
        AppIcon::Stop,
        AppIcon::PanelRight,
        AppIcon::CircleDot,
        AppIcon::MessageSquare,
        AppIcon::LayoutPanelLeft,
        AppIcon::Minus,
        AppIcon::Maximize,
        AppIcon::Brain,
        AppIcon::Wrench,
        AppIcon::Eye,
        AppIcon::Globe,
        AppIcon::Plug,
        AppIcon::Bot,
        AppIcon::ListChecks,
        AppIcon::SquareTerminal,
        AppIcon::MessageCircleQuestion,
        AppIcon::Pencil,
        AppIcon::Sparkles,
        AppIcon::Ellipsis,
        AppIcon::Github,
        AppIcon::Gitlab,
        AppIcon::WrapText,
        AppIcon::MarkUnread,
        AppIcon::ShieldQuestion,
        AppIcon::Reply,
        AppIcon::History,
        AppIcon::GitFork,
        AppIcon::Server,
        AppIcon::GitBranch,
        AppIcon::Workflow,
        AppIcon::ArrowRightLeft,
        AppIcon::LayoutGrid,
        AppIcon::CodeXml,
        AppIcon::Rocket,
        AppIcon::MessagesSquare,
        AppIcon::UserRound,
        AppIcon::Link,
        AppIcon::GitCommit,
        AppIcon::GitCompareArrows,
        AppIcon::Pin,
        AppIcon::Files,
        AppIcon::Share,
    ];

    #[test]
    fn tool_names_pick_category_glyphs() {
        let cases = [
            ("read_file", AppIcon::Eye),
            ("Read", AppIcon::Eye),
            ("search_files", AppIcon::Search),
            ("Grep", AppIcon::Search),
            ("list_dir", AppIcon::Folder),
            ("run_command", AppIcon::SquareTerminal),
            ("Bash", AppIcon::SquareTerminal),
            ("shell", AppIcon::SquareTerminal),
            ("write_file", AppIcon::Pencil),
            ("replace_in_file", AppIcon::Pencil),
            ("Edit", AppIcon::Pencil),
            ("WebFetch", AppIcon::Globe),
            ("web_search", AppIcon::Globe),
            ("mcp__headroom__compress", AppIcon::Plug),
            ("Task", AppIcon::Bot),
            ("TodoWrite", AppIcon::ListChecks),
            ("something_new", AppIcon::Wrench),
        ];
        for (name, icon) in cases {
            assert_eq!(tool_category(name).icon(), icon, "{name}");
        }
    }

    #[test]
    fn command_names_beat_edit_vocabulary() {
        assert_eq!(tool_category(" RUN_COMMAND "), ToolCategory::Command);
        assert_eq!(tool_category("webfetch"), ToolCategory::WebFetch);
        assert_eq!(tool_category("__proto__"), ToolCategory::Other);
    }

    #[test]
    fn tool_glyph_svgs_are_unmodified_lucide() {
        for icon in [
            AppIcon::Eye,
            AppIcon::Globe,
            AppIcon::Plug,
            AppIcon::Bot,
            AppIcon::ListChecks,
            AppIcon::SquareTerminal,
            AppIcon::Pencil,
            AppIcon::WrapText,
        ] {
            assert!(svg(icon).contains("lucide-static v0.577.0"), "{icon:?}");
        }
    }

    fn assert_valid_icon_svg(name: &str, markup: &str) {
        let doc = roxmltree::Document::parse(markup)
            .unwrap_or_else(|err| panic!("{name}: invalid SVG XML: {err}"));
        let root = doc.root_element();
        assert_eq!(
            root.tag_name().name(),
            "svg",
            "{name}: root element is not <svg>"
        );
        assert!(
            root.attribute("viewBox").is_some(),
            "{name}: missing viewBox"
        );
    }

    #[test]
    fn every_icon_uses_the_shared_stroke_grid() {
        for &icon in ALL {
            let markup = svg(icon);
            let doc = roxmltree::Document::parse(markup)
                .unwrap_or_else(|err| panic!("{icon:?}: invalid SVG XML: {err}"));
            let root = doc.root_element();
            assert_eq!(
                root.attribute("fill"),
                Some("none"),
                "{icon:?}: icons paint with strokes only"
            );
            let view_box = root.attribute("viewBox").unwrap_or_default();
            match view_box {
                "0 0 24 24" => {
                    assert_eq!(root.attribute("stroke"), Some("currentColor"), "{icon:?}");
                    assert_eq!(
                        root.attribute("stroke-width"),
                        Some("2"),
                        "{icon:?}: 24px-grid icons use a 2px stroke"
                    );
                    assert_eq!(root.attribute("stroke-linecap"), Some("round"), "{icon:?}");
                    assert_eq!(root.attribute("stroke-linejoin"), Some("round"), "{icon:?}");
                }
                "0 0 16 16" => {
                    // The custom sidebar toggles draw on a 16px grid with a 1.4px stroke,
                    // which matches the 2px stroke weight of the 24px set when scaled.
                    assert!(
                        doc.descendants().any(|node| {
                            node.is_element() && node.attribute("stroke-width") == Some("1.4")
                        }),
                        "{icon:?}: 16px-grid icon must use the 1.4px stroke"
                    );
                }
                other => panic!("{icon:?}: unexpected viewBox {other:?}"),
            }
        }
    }

    #[test]
    fn every_icon_asset_is_valid_svg() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/icons");
        let mut count = 0usize;
        for entry in std::fs::read_dir(&dir).expect("read assets/icons") {
            let path = entry.expect("icon dir entry").path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("svg") {
                continue;
            }
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_string();
            let markup = std::fs::read_to_string(&path).expect("read icon asset");
            assert_valid_icon_svg(&name, &markup);
            count += 1;
        }
        assert!(count > 0, "no SVG icons found under {}", dir.display());
    }

    #[test]
    fn icon_registry_has_no_missing_file() {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let files = [
            manifest.join("src/icons.rs"),
            manifest.join("src/view/inspector/source_control_icons.rs"),
        ];
        let mut checked = 0usize;
        for file in files {
            let source = std::fs::read_to_string(&file).expect("read icon module");
            let base = file.parent().expect("icon module directory");
            for chunk in source.split("include_str!(\"") {
                let Some((rel, _)) = chunk.split_once("\")") else {
                    continue;
                };
                if !rel.ends_with(".svg") {
                    continue;
                }
                let path = base.join(rel);
                assert!(
                    path.is_file(),
                    "{}: missing icon file {rel}",
                    file.display()
                );
                let markup = std::fs::read_to_string(&path).expect("read registered icon");
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default()
                    .to_string();
                assert_valid_icon_svg(&name, &markup);
                checked += 1;
            }
        }
        assert!(
            checked >= ALL.len(),
            "checked {checked} registered icon files for {} variants",
            ALL.len()
        );
        for &icon in ALL {
            assert_valid_icon_svg(&format!("{icon:?}"), svg(icon));
        }
    }
}
