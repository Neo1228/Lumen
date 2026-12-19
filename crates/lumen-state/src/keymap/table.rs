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
}

/// A row group in the Shortcuts pane and `/keys`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Global,
    Tabs,
    Navigation,
    Find,
    Editor,
    Terminal,
    Text,
}

impl Category {
    pub const ALL: [Category; 7] = [
        Category::Global,
        Category::Tabs,
        Category::Navigation,
        Category::Find,
        Category::Terminal,
        Category::Editor,
        Category::Text,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Category::Global => "Global",
            Category::Tabs => "Tabs",
            Category::Navigation => "Navigation",
            Category::Find => "Find",
            Category::Terminal => "Terminal Panes",
            Category::Editor => "Editors",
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
    use Category::{Editor, Find, Global, Navigation, Tabs, Terminal, Text};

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
            &["Mod+Shift+Up"],
        ),
        bindable(
            "chat.nextMessage",
            "Next chat message",
            Navigation,
            &["Mod+Alt+Down"],
            &["Mod+Shift+Down"],
        ),
        bindable(
            "chat.dictation",
            "Dictate in composer",
            Text,
            &["Mod+Shift+M"],
            &["Mod+Shift+M"],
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
    ];
}

pub use rows::ACTIONS;

/// The action with `id`.
pub(crate) fn action(id: &str) -> Option<&'static ActionDef> {
    ACTIONS.iter().find(|def| def.id == id)
}

/// Whether one chord can reach both actions.
pub(crate) fn scopes_overlap(a: Scope, b: Scope) -> bool {
    a == Scope::Global || b == Scope::Global || a == b
}
