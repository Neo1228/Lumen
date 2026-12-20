//! SidebarHome: this owner's own modules and state in `lumen-state`.
//!
//! Only the SidebarHome owner edits this file and the `sidebar_home_parts/` directory. Declare new modules with
//! `mod name;` (the file is `sidebar_home_parts/name.rs`) and re-export public items with
//! `pub use self::name::Item;`; callers outside the crate reach them as
//! `lumen_state::sidebar_home_parts::Item`.
//! New `State` fields go into [`Ext`], reached as `state.parts.sidebar_home`.

/// Fields this owner adds to `State`.
#[derive(Debug, Default)]
pub(crate) struct Ext {}
