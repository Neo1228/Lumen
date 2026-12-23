//! Browser-profile, embedded browser panel state and `/browser` commands.
//!
//! The browser is an external Chrome/Chromium-family process driven over CDP
//! (`lumen_integrations::browser`). Every slow action runs on a worker task;
//! the UI state below mirrors the last honest answer from that worker.

mod actions;
mod apply;
mod bookmarks;
mod commands;
mod cookie_import;
mod design;
mod input;
mod layout;
mod model;
mod ops;
mod page_menu;
mod prompt;
mod routing;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_round27;
mod text;

pub use self::design::{DESIGN_NOTE_KEY, DesignPick};
pub use self::layout::BrowserChrome;
pub(crate) use self::model::normalize_address;
pub use self::model::{
    BrowserBookmark, BrowserClearKind, BrowserLogTab, BrowserOverlay, BrowserUi, FrozenTab,
    LinkAsk, PickMode,
};
pub use self::page_menu::BrowserMenuAction;
pub(crate) use self::page_menu::PAGE_MENU_KEY;
pub(crate) use self::routing::forward_error_text;
pub use self::text::{download_text, status_text};

/// Test hook: browser operations on this thread start no real browser.
#[cfg(test)]
pub(crate) fn suppress_browser_ops() {
    actions::SUPPRESS_BROWSER_OPS.with(|flag| flag.set(true));
}
