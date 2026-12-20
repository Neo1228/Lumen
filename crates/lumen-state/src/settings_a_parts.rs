//! SettingsA: this owner's own modules and state in `lumen-state`.
//!
//! Only the SettingsA owner edits this file and the `settings_a_parts/` directory. Declare new modules with
//! `mod name;` (the file is `settings_a_parts/name.rs`) and re-export public items with
//! `pub use self::name::Item;`; callers outside the crate reach them as
//! `lumen_state::settings_a_parts::Item`.
//! New `State` fields go into [`Ext`], reached as `state.parts.settings_a`.

/// Fields this owner adds to `State`.
#[derive(Debug, Default)]
pub(crate) struct Ext {}
