//! Window, tab, sidebar, text-field, page and workspace rows.

use lumen_core::session::NEW_SESSION_TITLE;

use super::Category::{Bots, Find, Global, Navigation, QuickCommands, Settings, Tabs, Text};
use super::{ActionDef, Scope, bindable, fixed};

pub(super) static GENERAL: &[ActionDef] = &[
    // Global
    bindable(
        "app.settings",
        "Open settings",
        Global,
        &["Mod+,"],
        &["Mod+,"],
    )
    .palette("settings"),
    bindable(
        "palette.commands",
        "Command palette",
        Global,
        &["Mod+K"],
        &["Mod+K"],
    ),
    bindable(
        "palette.quickOpen",
        "Go to file",
        Global,
        &["Mod+P"],
        &["Mod+P"],
    )
    .palette("quick_open"),
    bindable(
        "palette.jump",
        "Jump to session or workspace",
        Global,
        &["Mod+J"],
        &["Mod+J"],
    )
    .palette("jump"),
    bindable(
        "session.new",
        NEW_SESSION_TITLE,
        Global,
        &["Mod+N"],
        &["Mod+N"],
    )
    .palette("new_session"),
    bindable(
        "project.openFolder",
        "Open Folder…",
        Global,
        &["Mod+O"],
        &["Mod+O"],
    ),
    bindable(
        "window.new",
        "New window",
        Global,
        &["Mod+Shift+N"],
        &["Mod+Shift+N"],
    )
    .palette("window_new"),
    bindable(
        "sidebar.toggle",
        "Toggle sidebar",
        Global,
        &["Mod+B"],
        &["Mod+B"],
    )
    .palette("toggle_sidebar"),
    bindable(
        "inspector.toggle",
        "Toggle inspector",
        Global,
        &["Mod+I"],
        &["Mod+I"],
    )
    .palette("toggle_inspector"),
    bindable(
        "run.stop",
        "Stop generation",
        Global,
        &["Mod+."],
        &["Mod+."],
    ),
    bindable(
        "zoom.in",
        "Zoom in",
        Global,
        &["Mod+=", "Mod+Shift+="],
        &["Mod+=", "Mod+Shift+="],
    ),
    bindable("zoom.out", "Zoom out", Global, &["Mod+-"], &["Mod+-"]),
    bindable("zoom.reset", "Reset zoom", Global, &["Mod+0"], &["Mod+0"]),
    fixed("app.quit", "Quit", Global, Scope::Global, &["Mod+Q"]),
    // Tabs
    bindable(
        "tab.newTerminal",
        "New terminal tab",
        Tabs,
        &["Mod+T"],
        &["Mod+T"],
    ),
    bindable(
        "tab.reopenClosed",
        "Reopen closed tab",
        Tabs,
        &["Mod+Shift+T"],
        &["Mod+Shift+T"],
    ),
    bindable(
        "tab.close",
        "Close active tab",
        Tabs,
        &["Mod+W"],
        &["Mod+W"],
    ),
    // Vim normal mode owns Cmd+R (redo), so the editor reads it first.
    bindable("tab.rename", "Rename active tab", Tabs, &["Mod+R"], &[]).after_target(),
    bindable(
        "tab.togglePin",
        "Pin or unpin tab",
        Tabs,
        &["Mod+Shift+P"],
        &["Mod+Shift+P"],
    ),
    bindable(
        "tab.moveLeft",
        "Move active tab left",
        Tabs,
        &["Mod+Shift+Alt+Left"],
        &[],
    ),
    bindable(
        "tab.moveRight",
        "Move active tab right",
        Tabs,
        &["Mod+Shift+Alt+Right"],
        &[],
    ),
    bindable(
        "tab.next",
        "Next tab",
        Navigation,
        &["Mod+Shift+]", "Mod+]"],
        &["Mod+Shift+]", "Mod+]"],
    ),
    bindable(
        "tab.previous",
        "Previous tab",
        Navigation,
        &["Mod+Shift+[", "Mod+["],
        &["Mod+Shift+[", "Mod+["],
    ),
    bindable(
        "tab.selectByIndex",
        "Select tab 1\u{2013}9",
        Navigation,
        &["Mod+1"],
        &["Mod+1"],
    )
    .digits(),
    bindable(
        "workspace.selectByIndex",
        "Select session 1\u{2013}9",
        Navigation,
        &["Mod+Alt+1"],
        &["Mod+Shift+1"],
    )
    .digits(),
    bindable(
        "workspace.previous",
        "Previous session",
        Navigation,
        &["Alt+Up"],
        &["Alt+Up"],
    ),
    bindable(
        "workspace.next",
        "Next session",
        Navigation,
        &["Alt+Down"],
        &["Alt+Down"],
    ),
    bindable(
        "history.back",
        "Go back",
        Navigation,
        &["Mod+Alt+Left"],
        &["Alt+Left"],
    ),
    bindable(
        "history.forward",
        "Go forward",
        Navigation,
        &["Mod+Alt+Right"],
        &["Alt+Right"],
    ),
    bindable(
        "chat.previousMessage",
        "Previous chat message",
        Navigation,
        &["Mod+Alt+Up"],
        &["Mod+Alt+Up"],
    ),
    bindable(
        "chat.nextMessage",
        "Next chat message",
        Navigation,
        &["Mod+Alt+Down"],
        &["Mod+Alt+Down"],
    ),
    bindable(
        "chat.dictation",
        "Dictate in composer",
        Text,
        &["Mod+E"],
        &["Mod+E"],
    ),
    bindable(
        "chat.dictationHold",
        "Hold to dictate",
        Text,
        &["Ctrl+Space"],
        &["Ctrl+Space"],
    ),
    // Find
    bindable(
        "sidebar.search.toggle",
        "Search workspace",
        Find,
        &["Mod+Shift+F"],
        &["Mod+Shift+F"],
    ),
    bindable(
        "sidebar.sourceControl.toggle",
        "Show Source Control",
        Find,
        &["Mod+Shift+G"],
        &["Mod+Shift+G"],
    ),
    bindable(
        "find",
        "Find in chat, editor or terminal",
        Find,
        &["Mod+F"],
        &["Mod+F"],
    )
    .after_target(),
];

pub(super) static TEXT: &[ActionDef] = &[
    // Text
    fixed(
        "input.send",
        "Send message",
        Text,
        Scope::Global,
        &["Enter"],
    ),
    fixed(
        "input.newline",
        "New line in the composer",
        Text,
        Scope::Global,
        &["Shift+Enter"],
    ),
    fixed(
        "input.escape",
        "Close picker or viewer, or stop",
        Text,
        Scope::Global,
        &["Esc"],
    ),
    fixed(
        "input.scroll",
        "Scroll the focused pane",
        Text,
        Scope::Global,
        &["PageUp", "PageDown"],
    ),
    fixed("edit.copy", "Copy", Text, Scope::Global, &["Mod+C"]),
    fixed("edit.cut", "Cut", Text, Scope::Global, &["Mod+X"]),
    fixed("edit.paste", "Paste", Text, Scope::Global, &["Mod+V"]),
    fixed(
        "edit.selectAll",
        "Select all",
        Text,
        Scope::Global,
        &["Mod+A"],
    ),
    fixed("edit.undo", "Undo", Text, Scope::Global, &["Mod+Z"]),
    fixed("edit.redo", "Redo", Text, Scope::Global, &["Mod+Shift+Z"]),
    // SetPanesC43: reference actions that map to existing Lumen features.
    bindable(
        "worktree.navigateUp",
        "Previous workspace",
        Global,
        &["Mod+Shift+Up"],
        &["Mod+Shift+Up"],
    ),
    bindable(
        "worktree.navigateDown",
        "Next workspace",
        Global,
        &["Mod+Shift+Down"],
        &["Mod+Shift+Down"],
    ),
    bindable(
        "workspace.openBoard",
        "Toggle workspace board",
        Global,
        &[],
        &[],
    ),
    bindable("view.tasks", "Open Tasks", Global, &[], &[]),
    bindable(
        "view.plugins",
        "Open Plugins",
        Global,
        &["Mod+Alt+X"],
        &["Mod+Shift+Y"],
    ),
    bindable(
        "sidebar.explorer.toggle",
        "Show Explorer",
        Global,
        &["Mod+Shift+E"],
        &["Mod+Shift+E"],
    ),
    bindable(
        "sidebar.ports.toggle",
        "Show Ports",
        Global,
        &["Mod+Shift+I"],
        &[],
    ),
    bindable(
        "sidebar.projects.toggleCollapse",
        "Collapse or expand projects",
        Global,
        // Reference mac default is Mod+Alt+P; Lumen's fixed editor.problems row already
        // uses that chord, so the mac default adds Shift to stay conflict-free.
        &["Mod+Alt+Shift+P"],
        &["Mod+Shift+H"],
    ),
    bindable(
        "terminal.toggleNativeChat",
        "Switch between chat and terminal",
        Global,
        &["Mod+Shift+J"],
        &["Mod+Shift+J", "Mod+Shift+F11"],
    ),
];

pub(super) static TABS: &[ActionDef] = &[
    // Tabs (SetPanesC43)
    bindable(
        "tab.closeAll",
        "Close all tabs",
        Tabs,
        &["Mod+Alt+W"],
        &["Mod+Alt+W"],
    ),
    bindable(
        "tab.nextSameType",
        "Next tab (same type)",
        Navigation,
        &["Mod+Alt+]"],
        &["Mod+Alt+]"],
    ),
    bindable(
        "tab.previousSameType",
        "Previous tab (same type)",
        Navigation,
        &["Mod+Alt+["],
        &["Mod+Alt+["],
    ),
    bindable(
        "tab.nextTerminal",
        "Next terminal tab",
        Navigation,
        &["Ctrl+PageDown"],
        &["Ctrl+PageDown"],
    ),
    bindable(
        "tab.previousTerminal",
        "Previous terminal tab",
        Navigation,
        &["Ctrl+PageUp"],
        &["Ctrl+PageUp"],
    ),
    // Reference default Ctrl+Tab: the chord model has no Tab key, so this row starts unbound.
    bindable(
        "tab.previousRecent",
        "Previous recent tab",
        Navigation,
        &[],
        &[],
    ),
    bindable(
        "tab.openQuickCommandsMenu",
        "Toggle Quick Commands menu",
        QuickCommands,
        &[],
        &[],
    ),
];

pub(super) static WORKSPACES: &[ActionDef] = &[
    // Reference actions for features Lumen has under another name (FeatureLeftovers57).
    bindable(
        "dashboard.toggle",
        "Toggle Agent Dashboard",
        Global,
        &[],
        &[],
    ),
    bindable(
        "floatingTerminal.toggle",
        "Toggle Floating Terminal",
        Global,
        &["Mod+Alt+A"],
        &["Mod+Alt+A"],
    )
    .after_target(),
    bindable(
        "floatingWorkspace.maximize",
        "Maximize Floating Workspace Panel",
        Global,
        &["Mod+Alt+Shift+A"],
        &[],
    )
    .after_target(),
    bindable(
        "floatingWorkspace.minimize",
        "Minimize Floating Workspace Panel",
        Global,
        &[],
        &[],
    ),
    // Reference default Mod+N / Mod+Shift+N: those chords open a session and a window here.
    bindable("workspace.create", "Create worktree", Global, &[], &[]),
    // Acts on the workspace whose context menu is open, so its Delete row can show the chord.
    bindable(
        "workspace.delete",
        "Delete worktree",
        Global,
        &["Mod+Shift+Backspace"],
        &["Mod+Shift+Backspace"],
    ),
    bindable(
        "workspace.rename",
        "Rename worktree",
        Global,
        &["Mod+Alt+R"],
        &[],
    )
    .after_target(),
    bindable(
        "tab.newBrowser",
        "New browser tab",
        Tabs,
        &["Mod+Shift+B"],
        &["Mod+Shift+B"],
    ),
];

pub(super) static SURFACES: &[ActionDef] = &[
    // Settings (SetPanesC43): Mod+F on the page focuses the search box via `find`.
    bindable("settings.search", "Search Settings", Settings, &[], &[]).scope(Scope::Settings),
    // Reference actions Lumen answers with its own surfaces. A chord that another row holds
    // by default stays unbound here; the user can bind it in Settings.
    bindable("sidebar.checks.toggle", "Show Checks", Global, &[], &[]),
    bindable(
        "sidebar.childWorkspaces.toggle",
        "Toggle child workspaces",
        Global,
        &[],
        &[],
    ),
    bindable(
        "sidebar.sleepingWorkspaces.toggle",
        "Toggle sleeping workspaces",
        Global,
        &[],
        &[],
    ),
    bindable(
        "sidebar.focusWorktreeList",
        "Focus workspace list",
        Global,
        &["Mod+Shift+0"],
        &["Mod+Shift+0"],
    ),
    bindable("app.forceReload", "Force reload", Global, &[], &[]),
];

pub(super) static PAGES: &[ActionDef] = &[
    bindable("page.search", "Search this page", Global, &[], &[]),
    bindable("tab.newAgent", "New agent tab", Tabs, &["Mod+Alt+T"], &[]),
    bindable(
        "tab.newMarkdown",
        "New markdown tab",
        Tabs,
        &["Mod+Shift+M"],
        &["Mod+Shift+M"],
    )
    .scope(Scope::Tabs),
    bindable(
        "tab.openMarkdown",
        "Open markdown tab",
        Tabs,
        &["Mod+Shift+O"],
        &["Mod+Shift+O"],
    )
    .scope(Scope::Tabs),
    bindable(
        "tab.newBrowserSplitRight",
        "New browser tab in right split",
        Tabs,
        &[],
        &[],
    ),
];

pub(super) static BOTS: &[ActionDef] = &[
    bindable("botItem.back", "Back to items", Bots, &[], &[]).scope(Scope::Bots),
    bindable(
        "botItem.previous",
        "Previous item",
        Bots,
        &["Alt+Shift+Up"],
        &["Alt+Shift+Up"],
    )
    .scope(Scope::Bots),
    bindable(
        "botItem.next",
        "Next item",
        Bots,
        &["Alt+Shift+Down"],
        &["Alt+Shift+Down"],
    )
    .scope(Scope::Bots),
];

/// Rows that also carry a runner in the app (`lumen-state` `keymap/actions.rs`).
pub static ADDED: &[ActionDef] = &[
    bindable(
        "sidebar_home.workspaceMenu",
        "Open the workspace menu",
        Navigation,
        &["Mod+Alt+M"],
        &["Ctrl+Alt+M"],
    ),
    bindable(
        "approval.approve",
        "Approve pending tool call",
        Global,
        &["Mod+Enter"],
        &["Mod+Enter"],
    )
    .scope(Scope::Approval)
    .palette("approve_pending"),
    bindable(
        "approval.deny",
        "Deny pending tool call",
        Global,
        &["Mod+Backspace"],
        &["Mod+Backspace"],
    )
    .scope(Scope::Approval)
    .palette("deny_pending"),
    bindable(
        "attention.next",
        "Go to next agent that needs you",
        Global,
        &["Mod+Alt+U"],
        &["Mod+Alt+U"],
    )
    .palette("next_waiting"),
];
