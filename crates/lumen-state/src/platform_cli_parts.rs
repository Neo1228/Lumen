//! PlatformCli: this owner's own modules and state in `lumen-state`.
//!
//! Only the PlatformCli owner edits this file and the `platform_cli_parts/` directory. Declare new modules with
//! `mod name;` (the file is `platform_cli_parts/name.rs`) and re-export public items with
//! `pub use self::name::Item;`; callers outside the crate reach them as
//! `lumen_state::platform_cli_parts::Item`.
//! New `State` fields go into [`Ext`], reached as `state.parts.platform_cli`.

/// Fields this owner adds to `State`.
#[derive(Debug, Default)]
pub(crate) struct Ext {}
