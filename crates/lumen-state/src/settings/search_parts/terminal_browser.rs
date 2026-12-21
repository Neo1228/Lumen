//! TerminalBrowser: searchable settings rows. See [`super`] for the format.
//!
//! Only the TerminalBrowser owner edits this file. Add rows such as
//! `entry(P::General, "my-row", "My setting", "extra search words"),`.

#[allow(
    unused_imports,
    reason = "`entry` and `P` are unused while the owner has not added a row yet"
)]
use super::super::nav::{SettingsEntry, SettingsPane as P, entry};

pub(super) const ENTRIES: &[SettingsEntry] = &[];
