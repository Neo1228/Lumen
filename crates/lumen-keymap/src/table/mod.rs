//! The one keymap table: every action with its id, title, category and per-platform default
//! chords. Chord dispatch, `/keys`, palette shortcut labels and the Shortcuts settings pane all
//! read it; nothing else names a chord.
//!
//! `Mod` is Command on
//! macOS and Control elsewhere. A key that is not a modifier chord in this host (`Ctrl+1` on
//! macOS, `Alt+1` elsewhere: Option+digit is text) is replaced by a `Mod+Alt` chord on macOS.
//! Elsewhere Ctrl+Alt is AltGr text input, so no default uses it.

use std::sync::LazyLock;

pub mod app;
mod browser;
mod editor;
mod git;
mod terminal;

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

/// Every action in table order: the order of the Shortcuts pane, `/keys`, conflict reports and
/// chord resolution.
pub static ACTIONS: LazyLock<Vec<ActionDef>> = LazyLock::new(|| {
    [
        app::GENERAL,
        terminal::SPLITS,
        editor::CORE,
        app::TEXT,
        app::TABS,
        browser::PANES,
        editor::PREVIEW,
        terminal::PANES,
        app::WORKSPACES,
        editor::FILES,
        browser::NAVIGATION,
        app::SURFACES,
        git::REVIEW,
        app::PAGES,
        browser::ANNOTATE,
        editor::CHANGES,
        terminal::KEYS,
        app::BOTS,
        app::ADDED,
    ]
    .concat()
});

/// The action with `id`.
pub fn action(id: &str) -> Option<&'static ActionDef> {
    ACTIONS.iter().find(|def| def.id == id)
}

/// The press-and-release action: its binding is a hold combination (`Ctrl+Space`), not a chord.
pub const HOLD_ACTION: &str = "chat.dictationHold";

/// Whether `id` is the hold-to-dictate row.
pub fn is_hold_action(id: &str) -> bool {
    id == HOLD_ACTION
}

/// Whether one chord can reach both actions.
pub fn scopes_overlap(a: Scope, b: Scope) -> bool {
    a == Scope::Global || b == Scope::Global || a == b
}

/// Whether one chord can reach both actions. A built-in text-editing row (Copy, Undo) belongs to
/// the focused text field, so a surface-scoped row such as the explorer's Undo does not clash
/// with it.
pub fn defs_overlap(a: &ActionDef, b: &ActionDef) -> bool {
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

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{ACTIONS, action};

    #[test]
    fn action_ids_are_unique_and_titled() {
        let mut seen: HashSet<&str> = HashSet::new();
        for def in ACTIONS.iter() {
            assert!(seen.insert(def.id), "duplicate action id {}", def.id);
            assert!(!def.title.trim().is_empty(), "{} has no title", def.id);
            assert!(action(def.id).is_some(), "{} is missing", def.id);
        }
    }
}
