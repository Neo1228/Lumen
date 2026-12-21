/// Normalized keyboard/paste input delivered to `AppSpec::on_key`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyInput {
    Text(String),
    Backspace,
    Delete,
    Enter,
    Newline,
    Escape,
    Tab,
    BackTab,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    Paste,
    CommandPalette,
    QuickOpen,
    JumpPalette,
    CloseTab,
    PreviousTab,
    NextTab,
    OpenSettings,
    NewSession,
    ToggleSidebar,
    ToggleInspector,
    Stop,
    Preedit(String),
    Copy,
    Cut,
    Undo,
    Redo,
    SelectAll,
    PageUp,
    PageDown,
    /// A modified key press for a hold action ([`HoldChord`]). Additive: press-only handlers
    /// ignore it; apps opt in by handling the variant.
    HoldPressed(HoldChord),
    /// The key or modifier of a hold press went up, or the window lost focus.
    HoldReleased,
}

/// Cursor request derived from the hit target under the pointer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorKind {
    #[default]
    Default,
    Pointer,
    Text,
    Crosshair,
    ResizeHorizontal,
    ResizeVertical,
    Grab,
    Grabbing,
}

/// Native window action requested by the app UI (used by non-macOS custom chrome).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowCommand {
    Minimize,
    ToggleMaximize,
    ToggleFullscreen,
    Close,
    Drag,
    /// Raise and focus the window (another window asked this one to come forward).
    Raise,
}

/// Modifiers of a [`Chord`]. `cmd` is the platform primary modifier: Command
/// on macOS, Control on Windows/Linux (mapped once in the window host).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChordMods {
    pub shift: bool,
    pub alt: bool,
    pub cmd: bool,
}

/// Key of a [`Chord`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChordKey {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Backspace,
    Delete,
    Enter,
    Insert,
    /// Function key `F1`..`F12`.
    F(u8),
    /// Lowercase ASCII character (`'s'`, `'a'`, `','`, `'1'`, ...). Only
    /// produced with the primary modifier held.
    Char(char),
}

/// A key press with modifiers, delivered to `AppSpec::on_chord` before the
/// plain [`KeyInput`] path. Chords: Shift+Right (extend selection),
/// Alt+Backspace (delete word), Cmd+Left (line start), Cmd+S (save),
/// Cmd+Shift+Z (redo), Alt+Enter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub key: ChordKey,
    pub mods: ChordMods,
}

impl Chord {
    /// True for exactly this key with exactly these modifiers.
    #[must_use]
    pub fn is(&self, key: ChordKey, shift: bool, alt: bool, cmd: bool) -> bool {
        self.key == key && self.mods == ChordMods { shift, alt, cmd }
    }
}

/// A key combination for press-and-hold actions: the press starts the action and the release
/// ends it. `mods.cmd` is the platform primary modifier; `ctrl` carries the Control key when it
/// is separate from that primary modifier (macOS), so `Ctrl+Space` stays distinct from
/// `Cmd+Space`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HoldChord {
    pub key: ChordKey,
    pub mods: ChordMods,
    pub ctrl: bool,
}

/// A key press for apps that own the keyboard (a terminal): delivered to
/// `AppSpec::on_raw_chord` while `wants_raw_ctrl` is true, before any other
/// handling. Unlike [`Chord`] it names the Control key itself, so
/// Ctrl+Arrow, Ctrl+Shift+C and the like stay distinguishable on every
/// platform.
///
/// What arrives: F1..F12 and Insert with any modifiers; Ctrl + arrows / Home /
/// End / PageUp / PageDown / Backspace / Delete / Enter; Ctrl+Shift+letter;
/// Alt+letter (on macOS the base letter of the physical key, not the composed
/// `å`, so Option can act as Meta). Plain Ctrl+letter stays a control byte
/// through `KeyInput::Text`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawChord {
    pub key: ChordKey,
    /// `cmd` is the Command key on macOS and always false elsewhere (Control
    /// is reported by `ctrl`, Super is the OS key and never delivered).
    pub mods: ChordMods,
    pub ctrl: bool,
}

/// A primary-button press delivered to `AppSpec::on_pointer_down_ext`.
#[derive(Clone, Debug, PartialEq)]
pub struct PointerDown {
    /// Logical position.
    pub x: f32,
    pub y: f32,
    /// Hit key under the pointer (the window-drag region is filtered out).
    pub key: Option<String>,
    /// Modifiers held at the press (`cmd` = Command on macOS, Control elsewhere).
    pub mods: ChordMods,
    /// 1, 2 or 3: presses within 400 ms and 4 px of each other count up; the
    /// fourth press starts again at 1.
    pub clicks: u8,
}

/// What the platform's input method reports for the focused text input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImeEvent {
    /// The composition changed. `cursor` is the IME's highlighted/caret range
    /// inside `text` (byte offsets); an empty `text` clears the composition.
    Preedit {
        text: String,
        cursor: Option<(usize, usize)>,
    },
    /// The composition ended with this final text.
    Commit(String),
    /// The input method went away (focus lost, source switched): drop the
    /// composition without inserting it.
    Clear,
}

/// Stable identifier of a node in the accessibility tree.
///
/// Keys are the authoring identity; a `TreeId` is the id a screen reader sees.
/// [`TreeId::from_key`] uses the same derivation as the accessibility tree, so
/// an app can focus a node it only knows by key, and an assistive tool can hand
/// an id back without knowing the key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TreeId(pub u64);

impl TreeId {
    /// The tree id an accessibility node for `key` gets when no earlier key
    /// collides with it.
    #[must_use]
    pub fn from_key(key: &str) -> Self {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for byte in key.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        Self(if hash == 0 { 1 } else { hash })
    }
}

/// A request from the app to move keyboard focus (`AppSpec::focus_request`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FocusTarget {
    /// Focus the element with this key (shows the focus ring). Applied as soon
    /// as the element exists, so a menu can request its first item in the same
    /// update that opens it.
    Key(String),
    /// Focus the element whose accessibility-tree node has this id.
    TreeId(TreeId),
    /// Remove keyboard focus.
    Clear,
}

/// Backwards-compatible name of a focus request.
pub type FocusRequest = FocusTarget;
