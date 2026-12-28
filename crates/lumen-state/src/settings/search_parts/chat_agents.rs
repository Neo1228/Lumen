//! ChatAgents: searchable settings rows. See [`super`] for the format.
//!
//! Only the ChatAgents owner edits this file. Add rows such as
//! `entry(P::General, "my-row", "My setting", "extra search words"),`.

use super::super::nav::{SettingsEntry, SettingsPane as P, entry};

pub(super) const ENTRIES: &[SettingsEntry] = &[entry(
    P::Agent,
    "command-sandbox",
    "Command sandbox",
    "seatbelt bubblewrap isolation confine network secrets shell",
)];
