//! TerminalBrowser: this owner's own modules and state in `lumen-state`.
//!
//! Only the TerminalBrowser owner edits this file and the `terminal_browser_parts/` directory. Declare new modules with
//! `mod name;` (the file is `terminal_browser_parts/name.rs`) and re-export public items with
//! `pub use self::name::Item;`; callers outside the crate reach them as
//! `lumen_state::terminal_browser_parts::Item`.
//! New `State` fields go into [`Ext`], reached as `state.parts.terminal_browser`.

/// Fields this owner adds to `State`.
#[derive(Debug, Default)]
pub(crate) struct Ext {}
