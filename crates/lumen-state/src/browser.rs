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
mod page_menu;
mod prompt;
mod routing;
pub(crate) mod suggest;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_library;

use lumen_integrations::browser::panel::{layout, model, text};

pub use self::design::DESIGN_NOTE_KEY;
pub use self::page_menu::BrowserMenuAction;
pub(crate) use self::page_menu::PAGE_MENU_KEY;
pub(crate) use self::routing::forward_error_text;
pub use lumen_integrations::browser::panel::layout::BrowserChrome;
pub(crate) use lumen_integrations::browser::panel::model::normalize_address;
pub use lumen_integrations::browser::panel::model::{
    BrowserBookmark, BrowserLogTab, BrowserOverlay, BrowserUi, FrozenTab, LinkAsk, PickMode,
};
pub use lumen_integrations::browser::panel::text::{download_text, status_text};

/// Test hook: browser operations on this thread start no real browser.
#[cfg(test)]
pub(crate) fn suppress_browser_ops() {
    actions::SUPPRESS_BROWSER_OPS.with(|flag| flag.set(true));
}
