//! A Vim engine: counts, operators, motions, text objects, registers, marks, visual modes,
//! search, `.` repeat, macros, undo and an Ex command line.
//!
//! The engine owns no UI and no file. A host hands it keys together with a [`Buffer`] (text and
//! cursor) and a [`VimHost`] (clipboard, visible lines) and gets back [`VimEvent`]s for what only
//! the host can do (`:w`, `:q`, `:e`). Behaviour follows Vim's own documentation (`:help` topics
//! are cited where a rule is not obvious); the keymap corpus in `tests/` pins it.
//!
//! Grammar, as in `:help operator`: `["x][count]{operator}[count]{motion | object}`, where a
//! doubled operator (`dd`, `>>`, `gUU`) works on whole lines.

mod buffer;
mod engine;
mod ex;
mod fold;
mod motion;
mod object;
mod pattern;
mod register;
mod sentence;

#[cfg(test)]
mod tests;

pub use buffer::{Buffer, Edit, Marks};
pub use engine::Vim;
pub use motion::{Motion, ViewInfo};
pub use register::{Kind as RegisterKind, Reg, Registers};

/// Keys the host translates into for the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VimKey {
    Char(char),
    /// A control chord (`Ctrl('r')` is Ctrl-R).
    Ctrl(char),
    Left,
    Right,
    Up,
    Down,
    Enter,
    Escape,
    Backspace,
    Delete,
    Tab,
    Home,
    End,
    PageUp,
    PageDown,
}

/// What kind of visual selection is active.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisualKind {
    Char,
    Line,
    Block,
}

/// Which command line is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmdKind {
    /// `:`
    Ex,
    /// `/`
    SearchForward,
    /// `?`
    SearchBackward,
}

impl CmdKind {
    pub const fn prompt(self) -> char {
        match self {
            Self::Ex => ':',
            Self::SearchForward => '/',
            Self::SearchBackward => '?',
        }
    }
}

/// The engine's mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Normal,
    Insert,
    Replace,
    Visual(VisualKind),
    Command(CmdKind),
}

impl Mode {
    /// The label of the mode line (`:help showmode`).
    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Insert => "INSERT",
            Self::Replace => "REPLACE",
            Self::Visual(VisualKind::Char) => "VISUAL",
            Self::Visual(VisualKind::Line) => "VISUAL LINE",
            Self::Visual(VisualKind::Block) => "VISUAL BLOCK",
            Self::Command(_) => "COMMAND",
        }
    }
}

/// Where `zz zt zb` want the cursor line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollTo {
    Center,
    Top,
    Bottom,
}

/// Something only the host can do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VimEvent {
    /// `:w [path]`; `force` for `:w!` (overwrite a file that exists or changed on disk).
    Write { path: Option<String>, force: bool },
    /// `:q` / `:q!` (also `ZZ` after the write, `ZQ`).
    Quit { force: bool },
    /// `:wq`, `:x`, `ZZ`.
    WriteQuit,
    /// `:e [path]`; `force` for `:e!` (reload).
    Edit { path: Option<String>, force: bool },
    /// `zz`, `zt`, `zb`.
    Scroll(ScrollTo),
}

/// Services the engine needs from its host.
pub trait VimHost {
    /// Text of the system clipboard, when it can be read.
    fn read_clipboard(&mut self) -> Option<String>;
    /// Replace the system clipboard. False when it is unavailable.
    fn write_clipboard(&mut self, text: &str) -> bool;
    /// The window on the text (for `H M L` and page scrolling).
    fn view(&self) -> ViewInfo {
        ViewInfo::default()
    }
    /// Name of the buffer's file, for the `%` register and `CTRL-R %`.
    fn file_name(&mut self) -> Option<String> {
        None
    }
    /// Contents of `path` for `:read`; errors are the message to show (`E484: ...`).
    fn read_file(&mut self, path: &str) -> Result<String, String> {
        Err(format!("E484: Can't open file {path}"))
    }
    /// Write `text` to `path` (`:w >> path`, `:{range}w path`); `append` for `>>`, `force` for
    /// `!`. Gives the message to show.
    fn write_file(
        &mut self,
        path: &str,
        _text: &str,
        _append: bool,
        _force: bool,
    ) -> Result<String, String> {
        Err(format!("E212: Can't open file for writing: {path}"))
    }
    /// Screen rows the line `text` (no line break) takes when wrapped; 1 for a host that does
    /// not wrap.
    fn line_rows(&self, _text: &str) -> usize {
        1
    }
}

/// Which kinds of number `CTRL-A` / `CTRL-X` recognise (`:help 'nrformats'`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NumberFormats {
    pub bin: bool,
    pub octal: bool,
    pub hex: bool,
    pub alpha: bool,
    pub unsigned: bool,
}

impl Default for NumberFormats {
    fn default() -> Self {
        Self {
            bin: true,
            octal: true,
            hex: true,
            alpha: false,
            unsigned: false,
        }
    }
}

/// Settings `:set` changes (`:help options`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub ignore_case: bool,
    pub smart_case: bool,
    pub hlsearch: bool,
    pub incsearch: bool,
    pub wrapscan: bool,
    pub tabstop: usize,
    pub shiftwidth: usize,
    pub expandtab: bool,
    pub autoindent: bool,
    /// `clipboard=unnamedplus`: every unnamed yank/delete/put uses the system clipboard.
    pub unnamed_plus: bool,
    pub number: bool,
    pub relative_number: bool,
    pub number_formats: NumberFormats,
}

impl Options {
    /// 'shiftwidth', which is 'tabstop' when it is 0.
    pub fn shift_width(&self) -> usize {
        if self.shiftwidth == 0 {
            self.tabstop.max(1)
        } else {
            self.shiftwidth
        }
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            ignore_case: false,
            smart_case: false,
            hlsearch: true,
            incsearch: true,
            wrapscan: true,
            tabstop: 4,
            shiftwidth: 4,
            expandtab: true,
            autoindent: true,
            unnamed_plus: true,
            number: true,
            relative_number: false,
            number_formats: NumberFormats::default(),
        }
    }
}

/// A selection the view paints: charwise or linewise spans in byte offsets, or block rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub kind: VisualKind,
    /// Byte ranges, one per line for a block, one otherwise.
    pub spans: Vec<std::ops::Range<usize>>,
}
