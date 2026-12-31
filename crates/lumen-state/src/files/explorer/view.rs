//! View-model types of the file explorer: inline input mode and selection mode.

/// Which inline input is open in the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlineMode {
    Rename,
    NewFile,
    NewFolder,
}

/// The inline input as the view draws it: mode, target path (the renamed path or the parent
/// folder for a new entry) and the text typed so far.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileInlineView {
    pub mode: InlineMode,
    pub target: String,
    pub text: String,
}

/// Selection mode of a row click or keyboard move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectMode {
    Single,
    Toggle,
    Range,
}
