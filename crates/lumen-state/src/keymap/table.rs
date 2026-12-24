//! The one keymap table: every action with its id, title, category and per-platform default
//! chords. Chord dispatch, `/keys`, palette shortcut labels and the Shortcuts settings pane all
//! read it; nothing else names a chord.
//!
//! `Mod` is Command on
//! macOS and Control elsewhere. A key that is not a modifier chord in this host (`Ctrl+1` on
//! macOS, `Alt+1` elsewhere: Option+digit is text) is replaced by a `Mod+Alt` chord on macOS.
//! Elsewhere Ctrl+Alt is AltGr text input, so no default uses it.

use std::sync::LazyLock;

/// Where an action fires; two actions conflict when one chord reaches both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Anywhere in the window.
    Global,
    /// Only while the file editor has the keyboard.
    Editor,
    /// Only while the browser panel has focus or is open.
    Browser,
    /// Only on the Settings page.
    Settings,
    /// Only while the file explorer has the keyboard.
    Explorer,
    /// Only while a diff or the changes view has the keyboard.
    Diff,
    /// Only on the Bots settings page.
    Bots,
    /// Tab-strip actions that yield to focused editors and other surfaces.
    Tabs,
    /// Only while a tool call waits for approval and the composer is empty.
    Approval,
}

impl Scope {
    pub const ALL: [Scope; 9] = [
        Scope::Global,
        Scope::Editor,
        Scope::Browser,
        Scope::Settings,
        Scope::Explorer,
        Scope::Diff,
        Scope::Bots,
        Scope::Tabs,
        Scope::Approval,
    ];

    /// English name of the scope as the Shortcuts pane shows it.
    pub const fn title(self) -> &'static str {
        match self {
            Scope::Global => "Anywhere",
            Scope::Editor => "Editor",
            Scope::Browser => "Browser",
            Scope::Settings => "Settings page",
            Scope::Explorer => "File explorer",
            Scope::Diff => "Changes view",
            Scope::Bots => "Bots page",
            Scope::Tabs => "Tabs",
            Scope::Approval => "Pending approval",
        }
    }
}

/// A row group in the Shortcuts pane and `/keys`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Global,
    Tabs,
    Navigation,
    QuickCommands,
    Find,
    Editor,
    Browser,
    Terminal,
    Settings,
    Text,
    Explorer,
    Bots,
}

impl Category {
    pub const ALL: [Category; 12] = [
        Category::Global,
        Category::Tabs,
        Category::Navigation,
        Category::QuickCommands,
        Category::Find,
        Category::Editor,
        Category::Browser,
        Category::Terminal,
        Category::Settings,
        Category::Text,
        Category::Explorer,
        Category::Bots,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Category::Global => "Global",
            Category::Tabs => "Tabs",
            Category::Navigation => "Tab Navigation",
            Category::QuickCommands => "Quick Commands",
            Category::Find => "Find",
            Category::Terminal => "Terminal Panes",
            Category::Editor => "Editors",
            Category::Browser => "Browser",
            Category::Settings => "Settings",
            Category::Text => "Text",
            Category::Explorer => "File Explorer",
            Category::Bots => "Bots",
        }
    }
}

/// How an action's chord is handled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The user can rebind it; the keymap dispatches it.
    Bindable,
    /// Owned by a text field, the editor or the host; listed for reference, never rebound.
    Fixed,
}

/// One row of the keymap.
#[derive(Clone, Copy, Debug)]
pub struct ActionDef {
    pub id: &'static str,
    pub title: &'static str,
    pub category: Category,
    pub scope: Scope,
    pub kind: Kind,
    /// Default chords on macOS and elsewhere (`Mod+Shift+T` text, see `chord::parse`).
    pub mac: &'static [&'static str],
    pub other: &'static [&'static str],
    /// Palette command whose row shows this action's chord.
    pub palette: &'static str,
    /// One binding stands for the digits 1 to 9 (`Mod+1` fires for `Mod+3`).
    pub digits: bool,
    /// A text target handles the chord before this action (find, history while editing).
    pub after_target: bool,
}

pub(in crate::keymap) const fn bindable(
    id: &'static str,
    title: &'static str,
    category: Category,
    mac: &'static [&'static str],
    other: &'static [&'static str],
) -> ActionDef {
    ActionDef {
        id,
        title,
        category,
        scope: Scope::Global,
        kind: Kind::Bindable,
        mac,
        other,
        palette: "",
        digits: false,
        after_target: false,
    }
}

pub(in crate::keymap) const fn fixed(
    id: &'static str,
    title: &'static str,
    category: Category,
    scope: Scope,
    chords: &'static [&'static str],
) -> ActionDef {
    ActionDef {
        id,
        title,
        category,
        scope,
        kind: Kind::Fixed,
        mac: chords,
        other: chords,
        palette: "",
        digits: false,
        after_target: false,
    }
}

impl ActionDef {
    pub(in crate::keymap) const fn palette(mut self, command: &'static str) -> Self {
        self.palette = command;
        self
    }

    pub(in crate::keymap) const fn digits(mut self) -> Self {
        self.digits = true;
        self
    }

    pub(in crate::keymap) const fn after_target(mut self) -> Self {
        self.after_target = true;
        self
    }

    pub(in crate::keymap) const fn scope(mut self, scope: Scope) -> Self {
        self.scope = scope;
        self
    }

    /// Defaults for the running platform.
    pub fn defaults(&self) -> &'static [&'static str] {
        if cfg!(target_os = "macos") {
            self.mac
        } else {
            self.other
        }
    }
}

mod rows {
    use super::*;
    use Category::{
        Bots, Browser, Editor, Explorer, Find, Global, Navigation, QuickCommands, Settings, Tabs,
        Terminal, Text,
    };

    /// The frozen base rows. Do not add rows here: add them to `keymap/parts/<owner>.rs`.
    pub(super) static BASE: &[ActionDef] = &[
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
            crate::model::NEW_SESSION_TITLE,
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
        // Terminal panes
        bindable(
            "terminal.splitRight",
            "Split terminal right",
            Terminal,
            &["Mod+D"],
            &["Mod+Shift+D"],
        )
        // Vim normal mode owns Cmd+D (scroll), so the editor reads it first.
        .after_target()
        .palette("split_terminal"),
        bindable(
            "terminal.splitDown",
            "Split terminal down",
            Terminal,
            &["Mod+Shift+D"],
            &["Mod+Shift+\\"],
        )
        .palette("split_vertical"),
        // Editor (owned by the editor; listed so `/keys` and the pane are complete)
        fixed(
            "editor.save",
            "Save file",
            Editor,
            Scope::Editor,
            &["Mod+S"],
        ),
        fixed(
            "editor.findNext",
            "Find next",
            Editor,
            Scope::Editor,
            &["Mod+G"],
        ),
        fixed(
            "editor.replace",
            "Replace in file",
            Editor,
            Scope::Editor,
            &["Mod+Alt+F"],
        ),
        fixed(
            "editor.gotoLine",
            "Go to line",
            Editor,
            Scope::Editor,
            &["Mod+L"],
        ),
        fixed(
            "editor.comment",
            "Toggle line comment",
            Editor,
            Scope::Editor,
            &["Mod+/"],
        ),
        fixed(
            "editor.definition",
            "Go to definition",
            Editor,
            Scope::Editor,
            &["Mod+Alt+D"],
        ),
        fixed(
            "editor.hover",
            "Show hover",
            Editor,
            Scope::Editor,
            &["Mod+Alt+I"],
        ),
        fixed(
            "editor.rename",
            "Rename symbol",
            Editor,
            Scope::Editor,
            &["Mod+Alt+N"],
        ),
        fixed(
            "editor.complete",
            "Complete",
            Editor,
            Scope::Editor,
            &["Mod+Alt+K"],
        ),
        fixed(
            "editor.problems",
            "Toggle problems",
            Editor,
            Scope::Editor,
            &["Mod+Alt+P"],
        ),
        fixed(
            "editor.breakpoint",
            "Toggle breakpoint",
            Editor,
            Scope::Editor,
            &["Mod+Alt+B"],
        ),
        fixed(
            "editor.gotoSymbol",
            "Go to symbol in file",
            Editor,
            Scope::Editor,
            &["Mod+Shift+O"],
        ),
        fixed(
            "editor.split",
            "Split editor",
            Editor,
            Scope::Editor,
            &["Mod+\\"],
        ),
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
        // Browser (SetPanesC43)
        bindable(
            "browser.showHistory",
            "Show Browser History",
            Browser,
            &["Mod+Y"],
            &["Mod+H"],
        )
        .scope(Scope::Browser),
        bindable(
            "browser.hardReload",
            "Hard Reload Browser Page",
            Browser,
            &["Mod+Shift+R"],
            &["Mod+Shift+R"],
        )
        .scope(Scope::Browser),
        // Editor additions (SetPanesC43): listed for reference, scoped to the viewer.
        bindable(
            "editor.markdownPreview",
            "Show Markdown Preview",
            Editor,
            &["Mod+Shift+V"],
            &["Mod+Shift+V"],
        )
        .scope(Scope::Editor),
        // Terminal pane additions (SetPanesC43)
        bindable("terminal.clear", "Clear active pane", Terminal, &[], &[]),
        bindable(
            "terminal.equalizePaneSizes",
            "Equalize pane sizes",
            Terminal,
            &[],
            &[],
        ),
        bindable(
            "terminal.expandPane",
            "Expand or collapse pane",
            Terminal,
            &["Mod+Shift+Enter"],
            &["Mod+Shift+Enter"],
        ),
        bindable(
            "terminal.copySessionId",
            "Copy Session ID",
            Terminal,
            &[],
            &[],
        ),
        bindable(
            "terminal.clearPaneTitle",
            "Clear Pane Title",
            Terminal,
            &[],
            &[],
        ),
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
        bindable(
            "fileExplorer.copyPath",
            "Copy file path",
            Explorer,
            &["Mod+Alt+C"],
            &["Mod+Alt+C"],
        )
        .scope(Scope::Explorer)
        .after_target(),
        bindable(
            "fileExplorer.copyRelativePath",
            "Copy relative file path",
            Explorer,
            &["Mod+Alt+Shift+C"],
            &["Mod+Alt+Shift+C"],
        )
        .scope(Scope::Explorer)
        .after_target(),
        bindable(
            "editor.toggleWordWrap",
            "Toggle Word Wrap",
            Editor,
            // Reference default Alt+Z: a letter needs Mod in this chord model.
            &[],
            &[],
        )
        .scope(Scope::Editor),
        // Browser. The reference defaults Mod+[ / Mod+] / Alt+Left / Alt+Right / Mod+R / Mod+F
        // are taken here by tab, history, rename and find actions, so these start unbound.
        bindable("browser.back", "Go Back in Browser", Browser, &[], &[]).scope(Scope::Browser),
        bindable(
            "browser.forward",
            "Go Forward in Browser",
            Browser,
            &[],
            &[],
        )
        .scope(Scope::Browser),
        bindable(
            "browser.reload",
            "Reload Browser Page",
            Browser,
            &[],
            &["Mod+R"],
        )
        .scope(Scope::Browser),
        bindable("browser.find", "Find in Browser", Browser, &[], &[]).scope(Scope::Browser),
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
        bindable(
            "sourceControl.sendReviewNotes",
            "Send review notes to agent",
            Global,
            &[],
            &[],
        ),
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
        bindable(
            "browser.focusAddressBar",
            "Focus browser address bar",
            Browser,
            &["Mod+L"],
            &["Mod+L"],
        )
        .scope(Scope::Browser),
        bindable(
            "browser.grabElement",
            "Grab page element",
            Browser,
            &[],
            &[],
        )
        .scope(Scope::Browser),
        bindable(
            "browser.annotateElement",
            "Annotate page element",
            Browser,
            &["Mod+Shift+C"],
            &[],
        )
        .scope(Scope::Browser),
        bindable(
            "editor.copyContext",
            "Copy context",
            Editor,
            &["Mod+Alt+C"],
            &["Mod+Alt+C"],
        )
        .scope(Scope::Editor)
        .after_target(),
        bindable(
            "editor.nextChange",
            "Go to next change",
            Editor,
            &["F7"],
            &["F7"],
        )
        .scope(Scope::Diff),
        bindable(
            "editor.previousChange",
            "Go to previous change",
            Editor,
            &["Shift+F7"],
            &["Shift+F7"],
        )
        .scope(Scope::Diff),
        bindable(
            "editor.addReviewNote",
            "Add review note",
            Editor,
            &["Mod+Shift+A"],
            &["Mod+Shift+A"],
        )
        .scope(Scope::Diff),
        bindable(
            "editor.toggleChangesView",
            "Toggle changes view",
            Editor,
            &[],
            &[],
        )
        .scope(Scope::Editor),
        bindable("editor.navigateBack", "Navigate back", Editor, &[], &[]).scope(Scope::Editor),
        bindable(
            "editor.navigateForward",
            "Navigate forward",
            Editor,
            &[],
            &[],
        )
        .scope(Scope::Editor),
        bindable(
            "editor.goToSymbolInWorkspace",
            "Go to symbol in workspace",
            Editor,
            &["Mod+Shift+S"],
            &["Mod+Shift+S"],
        )
        .scope(Scope::Editor),
        bindable(
            "fileExplorer.undo",
            "Undo file operation",
            Explorer,
            &["Mod+Z"],
            &["Mod+Z"],
        )
        .scope(Scope::Explorer),
        bindable(
            "fileExplorer.redo",
            "Redo file operation",
            Explorer,
            &["Mod+Shift+Z"],
            &["Mod+Shift+Z", "Mod+Y"],
        )
        .scope(Scope::Explorer),
        bindable(
            "fileExplorer.delete",
            "Delete file",
            Explorer,
            &["Mod+Backspace"],
            &["Mod+Backspace"],
        )
        .scope(Scope::Explorer),
        bindable(
            "fileExplorer.toggleDotfiles",
            "Toggle dotfiles",
            Explorer,
            &["Mod+Shift+."],
            &["Mod+Shift+."],
        )
        .scope(Scope::Explorer),
        bindable(
            "terminal.closePane",
            "Close active pane",
            Terminal,
            &[],
            &[],
        ),
        bindable(
            "terminal.focusNextPane",
            "Focus next pane",
            Terminal,
            &[],
            &[],
        ),
        bindable(
            "terminal.focusPreviousPane",
            "Focus previous pane",
            Terminal,
            &[],
            &[],
        ),
        bindable("terminal.search", "Search active pane", Terminal, &[], &[]),
        bindable("terminal.setTitle", "Set pane title", Terminal, &[], &[]),
        bindable(
            "terminal.copySelection",
            "Copy terminal selection",
            Terminal,
            &[],
            &["Mod+Shift+C"],
        ),
        bindable("terminal.paste", "Paste into terminal", Terminal, &[], &[]),
        bindable(
            "terminal.selectAll",
            "Select all terminal text",
            Terminal,
            &[],
            &[],
        ),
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
}

/// Every action: the frozen base rows, then each owner's rows (`keymap/parts/<owner>.rs`).
pub static ACTIONS: LazyLock<Vec<ActionDef>> = LazyLock::new(|| {
    let mut all = rows::BASE.to_vec();
    all.extend(super::parts::defs());
    all
});

/// The action with `id`.
pub(crate) fn action(id: &str) -> Option<&'static ActionDef> {
    ACTIONS.iter().find(|def| def.id == id)
}

/// The press-and-release action: its binding is a hold combination (`Ctrl+Space`), not a chord.
pub(crate) const HOLD_ACTION: &str = "chat.dictationHold";

/// Whether `id` is the hold-to-dictate row.
pub(crate) fn is_hold_action(id: &str) -> bool {
    id == HOLD_ACTION
}

/// Whether one chord can reach both actions.
pub(crate) fn scopes_overlap(a: Scope, b: Scope) -> bool {
    a == Scope::Global || b == Scope::Global || a == b
}

/// Whether one chord can reach both actions. A built-in text-editing row (Copy, Undo) belongs to
/// the focused text field, so a surface-scoped row such as the explorer's Undo does not clash
/// with it.
pub(crate) fn defs_overlap(a: &ActionDef, b: &ActionDef) -> bool {
    if !scopes_overlap(a.scope, b.scope) {
        return false;
    }
    let text_vs_surface = |text: &ActionDef, other: &ActionDef| {
        text.kind == Kind::Fixed
            && text.category == Category::Text
            && matches!(other.scope, Scope::Explorer | Scope::Diff | Scope::Bots)
    };
    !(text_vs_surface(a, b) || text_vs_surface(b, a))
}

/// The frozen base rows, for the part tests.
#[cfg(test)]
pub(super) fn base_rows() -> &'static [ActionDef] {
    rows::BASE
}
