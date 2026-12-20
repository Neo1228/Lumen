//! SettingsA: this owner's own view modules.
//!
//! Only the SettingsA owner edits this file and the `settings_a_parts/` directory. Declare a new view module with
//! `pub(in crate::view) mod name;` (the file is `settings_a_parts/name.rs`) and call it from the owner's
//! own files. New user-facing text must use catalog ids (`i18n/parts/settings_a.rs`); the raw-literal
//! lint in `view/i18n.rs` scans this directory automatically.

pub(in crate::view) mod bare_segments;
pub(in crate::view) mod card_shadow;
pub(in crate::view) mod plain_link_row;
pub(in crate::view) mod surface_tiles;
