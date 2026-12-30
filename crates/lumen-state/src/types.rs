//! Small shared value types: picker/tab/drag enums and view-facing records.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerKind {
    None,
    Models,
    Modes,
    Efforts,
    Commands,
    Quick,
    Jump,
    Context,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CenterTab {
    Chat,
    Terminal,
    Settings,
    Inbox,
    Tasks,
    PullRequest,
    /// An open file buffer drawn in the centre pane.
    Editor,
    /// The source-control diff or conflict view drawn in the centre pane.
    Diff,
    /// The embedded browser drawn in the centre pane.
    Browser,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum JumpTarget {
    Session(String),
    Workspace(String),
    PullRequest(String),
    Issue(String),
    Tab(lumen_core::tabs::TabKind),
    Bot(String),
    /// A user turn of the open chat, by message index.
    Prompt(usize),
}

/// The kind of a Jump palette row, used for filter chips, section headings and icons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JumpKind {
    Workspace,
    Session,
    PullRequest,
    Issue,
    Tab,
    Bot,
    Prompt,
}

/// What a Jump row's leading dot says about the thing it opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JumpStatus {
    #[default]
    Idle,
    /// An agent is mid-turn there.
    Working,
    /// Something finished there while the person was elsewhere.
    Unread,
    Sleeping,
}

/// The facts a Jump row shows beside its title: how long ago, which branch, which project.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JumpMeta {
    /// `3d`, `5h`, `12m`, `now`; empty when the age is unknown.
    pub age: String,
    /// Branch of a workspace row.
    pub branch: String,
    /// The repository (workspace, tab) or source (task) chip at the row's right end.
    pub project: String,
    pub status: JumpStatus,
    /// The workspace, session or tab the person is in right now.
    pub current: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JumpEntry {
    pub label: String,
    pub detail: String,
    pub(crate) target: JumpTarget,
    pub meta: JumpMeta,
}

impl JumpEntry {
    pub fn kind(&self) -> JumpKind {
        match self.target {
            JumpTarget::Session(_) => JumpKind::Session,
            JumpTarget::Workspace(_) => JumpKind::Workspace,
            JumpTarget::PullRequest(_) => JumpKind::PullRequest,
            JumpTarget::Issue(_) => JumpKind::Issue,
            JumpTarget::Tab(_) => JumpKind::Tab,
            JumpTarget::Bot(_) => JumpKind::Bot,
            JumpTarget::Prompt(_) => JumpKind::Prompt,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct InboxEntry {
    #[serde(default)]
    pub(crate) id: u64,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub ts: u64,
    #[serde(default)]
    pub read: bool,
    /// What a newer build stored and this one does not know.
    #[serde(flatten)]
    pub(crate) extra: lumen_core::lenient::Extra,
}

impl InboxEntry {
    /// Entry id (stable across reorder).
    #[must_use]
    pub const fn id(&self) -> u64 {
        self.id
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkspaceMeta {
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub status: String,
    /// What a newer build stored and this one does not know.
    #[serde(flatten)]
    pub(crate) extra: lumen_core::lenient::Extra,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragKind {
    LeftSidebar,
    RightSidebar,
    Split,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FocusedSeam {
    Sidebar,
    Inspector,
    Split(u32),
}

#[derive(Clone, Debug)]
pub struct ContextMenuState {
    pub x: f32,
    pub y: f32,
    pub key: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LayoutWidths {
    pub rail: f32,
    pub sidebar: f32,
    pub inspector: f32,
    pub main: f32,
    /// The inspector floats over the main pane (narrow window) instead of taking a column.
    pub inspector_overlay: bool,
}

pub(crate) use lumen_core::workbench::FocusArea;

#[derive(Clone, Debug)]
pub struct ViewerState {
    /// Bumped every time the viewer content is replaced (open, reload, git diff). Caches that
    /// derive from the content key on it: the same path/size/line count must not reuse stale
    /// wrap metrics after a different file or a reload takes its place.
    pub rev: u64,
    pub path: String,
    pub is_binary: bool,
    pub size: u64,
    /// Shared line buffer: clones (the split pane and stashed tabs) point at the same lines.
    #[expect(
        clippy::rc_buffer,
        reason = "edited in place through `Arc::make_mut`; splices change the length"
    )]
    pub lines: std::sync::Arc<Vec<String>>,
    /// Raw PNG bytes when the open file is a PNG image shown as a picture.
    pub image_png: Option<Vec<u8>>,
    /// Text encoding and line ending the file was decoded from (`None` for binary/hex).
    pub encoding: Option<&'static str>,
    pub eol: Option<&'static str>,
    pub truncated: bool,
    pub search: String,
    pub search_matches: Vec<usize>,
    pub search_index: usize,
    pub selected_line: Option<usize>,
}

/// Terminal screen text, cursor position, cursor visibility and whether the shell has exited.
pub(crate) type TerminalScreen = (Vec<String>, (u16, u16), bool, bool);
