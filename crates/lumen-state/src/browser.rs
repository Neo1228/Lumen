//! Browser-profile, embedded browser panel state and `/browser` commands.
//!
//! The browser is an external Chrome/Chromium-family process driven over CDP
//! (`lumen_integrations::browser`). Every slow action runs on a worker task;
//! the UI state below mirrors the last honest answer from that worker.

mod actions;
mod apply;
mod commands;
mod input;
mod layout;
mod model;
mod ops;
#[cfg(test)]
mod tests;

pub(crate) use self::model::normalize_address;
pub use self::model::{BrowserClearKind, BrowserLogTab, BrowserUi};
