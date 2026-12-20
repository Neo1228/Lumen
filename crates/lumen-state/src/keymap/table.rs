//! The one keymap table: every action with its id, title, category and per-platform default
//! chords. Chord dispatch, `/keys`, palette shortcut labels and the Shortcuts settings pane all
//! read it; nothing else names a chord.
//!
//! `Mod` is Command on
//! macOS and Control elsewhere. A key that is not a modifier chord in this host (`Ctrl+1` on
//! macOS, `Alt+1` elsewhere: Option+digit is text) is replaced by a `Mod+Alt` chord on macOS.
//! Elsewhere Ctrl+Alt is AltGr text input, so no default uses it.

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
}

impl Scope {
    pub const ALL: [Scope; 4] = [
        Scope::Global,
        Scope::Editor,
        Scope::Browser,
        Scope::Settings,
    ];

    /// English name of the scope as the Shortcuts pane shows it.
    pub const fn title(self) -> &'static str {
        match self {
            Scope::Global => "Anywhere",
            Scope::Editor => "Editor",
            Scope::Browser => "Browser",
            Scope::Settings => "Settings page",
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
}

impl Category {
    pub const ALL: [Category; 10] = [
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

const fn bindable(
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

const fn fixed(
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
    const fn palette(mut self, command: &'static str) -> Self {
        self.palette = command;
        self
    }

    const fn digits(mut self) -> Self {
        self.digits = true;
        self
    }

    const fn after_target(mut self) -> Self {
        self.after_target = true;
        self
    }

    const fn scope(mut self, scope: Scope) -> Self {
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
        Browser, Editor, Find, Global, Navigation, QuickCommands, Settings, Tabs, Terminal, Text,
    };

    pub static ACTIONS: &[ActionDef] = &[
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
            "Session history back",
            Navigation,
            &["Mod+Alt+Left"],
            &["Alt+Left"],
        ),
        bindable(
            "history.forward",
            "Session history forward",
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
            &["Mod+Shift+M"],
            &["Mod+Shift+M"],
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
            Global,
            &["Mod+Alt+C"],
            &["Mod+Alt+C"],
        )
        .after_target(),
        bindable(
            "fileExplorer.copyRelativePath",
            "Copy relative file path",
            Global,
            &["Mod+Alt+Shift+C"],
            &["Mod+Alt+Shift+C"],
        )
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
    ];
}

pub use rows::ACTIONS;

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
