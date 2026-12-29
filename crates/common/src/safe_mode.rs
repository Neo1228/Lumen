//! Safe mode: a start with everything third-party switched off (plugins, MCP servers, workspace
//! event hooks, automations and bot connectors), for recovering from a startup crash loop.
//!
//! The desktop sets the flag once before it builds its state. Loaders read it at their entry
//! point and pass it on, so tests exercise the gates without touching the process-wide flag.

use std::sync::atomic::{AtomicBool, Ordering};

static ACTIVE: AtomicBool = AtomicBool::new(false);

/// Switch safe mode on for the rest of the process.
pub fn enter() {
    ACTIVE.store(true, Ordering::Release);
}

/// Whether this process runs in safe mode.
#[must_use]
pub fn active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}
