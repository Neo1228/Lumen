//! TerminalBrowser: this owner's own view modules.
//!
//! Only the TerminalBrowser owner edits this file and the `terminal_browser_parts/` directory. Declare a new view module with
//! `pub(in crate::view) mod name;` (the file is `terminal_browser_parts/name.rs`) and call it from the owner's
//! own files. New user-facing text must use catalog ids (`crates/lumen-i18n/src/parts/terminal_browser.rs`); the raw-literal
//! lint in `view/i18n.rs` scans this directory automatically.

pub(in crate::view) mod dialog_kit;
pub(in crate::view) mod link_ask_dialog;
pub(in crate::view) mod ports_dialogs;
pub(in crate::view) mod quick_menu;
pub(in crate::view) mod remote_panel;
pub(in crate::view) mod ssh_dialog;
