//! The status line: one typed message with a role and its exact text.
//!
//! The status line used to be a free-form `String` whose meaning was recovered by comparing
//! text (267 writers). [`StatusMessage`] keeps the text identical — the pixel gate renders it —
//! while [`StatusKind`] says what it means, so behaviour (`tick` ageing, the quick-open index,
//! background tasks, save errors) matches on the kind and never on the wording.

use std::borrow::Cow;
use std::fmt;
use std::time::Instant;

/// The idle line.
pub(crate) fn ready_text() -> String {
    crate::i18n::tr("state.status.ready")
}

/// Shown when the system clipboard is unavailable and a copy did not happen.
pub(crate) fn copy_failed() -> String {
    crate::i18n::tr("state.status.copy_failed")
}

/// Shown when a selection is kept after the clipboard refused it.
pub(crate) fn clipboard_selection_kept() -> String {
    crate::i18n::tr("state.status.clipboard_kept")
}

/// Shown when a copy of the selection succeeded.
pub(crate) fn copied_selection() -> String {
    crate::i18n::tr("state.status.copied_selection")
}

/// Shown when there is no local edit to undo.
pub(crate) fn nothing_to_undo() -> String {
    crate::i18n::tr("state.status.nothing_to_undo")
}

/// Shown when there is no undone edit to redo.
pub(crate) fn nothing_to_redo() -> String {
    crate::i18n::tr("state.status.nothing_to_redo")
}

/// Set while the quick-open index is built in the background.
pub(crate) fn indexing_text() -> String {
    crate::i18n::tr("state.status.indexing")
}

/// The agent card's headline labels (`sidebar_plan`): the status line is redundant when it equals one.
pub(crate) fn card_waiting_for_approval() -> String {
    crate::i18n::tr("state.status.card.waiting")
}

pub(crate) fn card_thinking() -> String {
    crate::i18n::tr("state.status.card.thinking")
}

pub(crate) fn card_agents_running() -> String {
    crate::i18n::tr("state.status.card.agents_running")
}

pub(crate) fn card_working() -> String {
    crate::i18n::tr("state.status.card.working")
}

/// The line shown while the background command `label` runs.
pub(crate) fn working(label: &str) -> String {
    crate::i18n::tr_args(
        "state.status.working",
        &[("label", crate::i18n::Arg::Str(label))],
    )
}

/// What a status line means to the state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StatusKind {
    /// The idle line.
    Ready,
    /// The quick-open index is being built.
    Indexing,
    /// A background command runs (written by `working`).
    Working,
    /// A one-off confirmation of a completed action.
    Success,
    /// A failure the user can act on.
    Error,
    /// A save failed: the next successful save replaces only this.
    SaveFailed,
    /// Any other one-off message.
    Info,
}

impl StatusKind {
    /// True for kinds that report something went wrong.
    pub fn is_error(self) -> bool {
        matches!(self, Self::Error | Self::SaveFailed)
    }
}

/// The status line plus what it means.
///
/// Text is a `Cow` so the many literal statuses ("Ready", "Saved", …) never allocate and
/// `format!` ones own their buffer. Equality is kind + text; the moment it was set is metadata.
#[derive(Clone)]
pub struct StatusMessage {
    kind: StatusKind,
    text: Cow<'static, str>,
    since: Instant,
}

impl StatusMessage {
    /// Build a message of `kind` with `text`.
    fn new(kind: StatusKind, text: impl Into<Cow<'static, str>>) -> Self {
        Self {
            kind,
            text: text.into(),
            since: Instant::now(),
        }
    }

    /// The idle line.
    pub fn ready() -> Self {
        Self::new(StatusKind::Ready, ready_text())
    }

    /// The quick-open index is building.
    pub fn indexing() -> Self {
        Self::new(StatusKind::Indexing, indexing_text())
    }

    /// A background command runs.
    pub fn working(label: &str) -> Self {
        Self::new(StatusKind::Working, working(label))
    }

    /// A plain one-off message.
    pub fn info(text: impl Into<Cow<'static, str>>) -> Self {
        Self::new(StatusKind::Info, text)
    }

    /// An action completed ("Saved", "Copied …", …).
    pub fn success(text: impl Into<Cow<'static, str>>) -> Self {
        Self::new(StatusKind::Success, text)
    }

    /// A failure the user can act on.
    pub fn error(text: impl Into<Cow<'static, str>>) -> Self {
        Self::new(StatusKind::Error, text)
    }

    /// The session store could not be written.
    pub fn save_failed(text: impl Into<Cow<'static, str>>) -> Self {
        Self::new(StatusKind::SaveFailed, text)
    }

    /// What this line means.
    pub fn kind(&self) -> StatusKind {
        self.kind
    }

    /// The exact text the status bar renders.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// When this exact text was set; `tick` ages one-off lines back to `Ready`.
    pub fn since(&self) -> Instant {
        self.since
    }
}

impl fmt::Debug for StatusMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StatusMessage")
            .field("kind", &self.kind)
            .field("text", &self.text)
            .finish_non_exhaustive()
    }
}

impl fmt::Display for StatusMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl PartialEq for StatusMessage {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind && self.text == other.text
    }
}

impl Eq for StatusMessage {}

impl PartialEq<str> for StatusMessage {
    fn eq(&self, other: &str) -> bool {
        self.text == other
    }
}

impl PartialEq<&str> for StatusMessage {
    fn eq(&self, other: &&str) -> bool {
        self.text == *other
    }
}

impl PartialEq<String> for StatusMessage {
    fn eq(&self, other: &String) -> bool {
        self.text == other.as_str()
    }
}

impl PartialEq<StatusMessage> for str {
    fn eq(&self, other: &StatusMessage) -> bool {
        self == other.text
    }
}

impl PartialEq<StatusMessage> for &str {
    fn eq(&self, other: &StatusMessage) -> bool {
        *self == other.text
    }
}

impl PartialEq<StatusMessage> for String {
    fn eq(&self, other: &StatusMessage) -> bool {
        self.as_str() == other.text
    }
}

impl From<String> for StatusMessage {
    fn from(text: String) -> Self {
        Self::info(text)
    }
}

impl From<&str> for StatusMessage {
    fn from(text: &str) -> Self {
        Self::info(text.to_owned())
    }
}

impl std::ops::Deref for StatusMessage {
    type Target = str;

    fn deref(&self) -> &str {
        &self.text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructors_keep_their_exact_text_and_kind() {
        let table = [
            (StatusMessage::ready(), StatusKind::Ready, "Ready"),
            (StatusMessage::indexing(), StatusKind::Indexing, "Indexing…"),
            (
                StatusMessage::working("git status"),
                StatusKind::Working,
                "Working… git status",
            ),
            (
                StatusMessage::info("Copied 3 files"),
                StatusKind::Info,
                "Copied 3 files",
            ),
            (
                StatusMessage::success("Saved"),
                StatusKind::Success,
                "Saved",
            ),
            (
                StatusMessage::error("Could not open"),
                StatusKind::Error,
                "Could not open",
            ),
            (
                StatusMessage::save_failed("Could not save: disk full"),
                StatusKind::SaveFailed,
                "Could not save: disk full",
            ),
        ];
        for (message, kind, text) in table {
            assert_eq!(message.kind(), kind);
            assert_eq!(message.text(), text);
            assert_eq!(message, text);
        }
    }

    #[test]
    fn error_kinds_are_the_ones_worth_showing_as_errors() {
        assert!(StatusKind::Error.is_error());
        assert!(StatusKind::SaveFailed.is_error());
        for kind in [
            StatusKind::Ready,
            StatusKind::Indexing,
            StatusKind::Working,
            StatusKind::Success,
            StatusKind::Info,
        ] {
            assert!(!kind.is_error(), "{kind:?}");
        }
    }

    #[test]
    fn string_comparisons_see_the_text_only() {
        let message = StatusMessage::error("Could not save: disk full");
        assert_eq!(message, "Could not save: disk full");
        assert_eq!("Could not save: disk full", message);
        assert_eq!(message, String::from("Could not save: disk full"));
        assert_ne!(message, "Saved");
        assert!(message.starts_with("Could not save"));
        assert!(message.contains("disk full"));
    }
}
