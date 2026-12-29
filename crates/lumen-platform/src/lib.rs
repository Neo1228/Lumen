//! Platform services for Lumen, independent of the UI: the signed self-updater, opt-in telemetry,
//! crash reports, the local IPC endpoint the `lumen` CLI talks to, and the MCP server mode.
//!
//! Everything here is plain data and `std` I/O so it is testable against local fakes (a fake
//! release server, a scripted IPC or MCP client). `lumen-state` owns the live instances and the
//! desktop drives them from its tick; `lumen-cli` uses the client halves.
//! See `docs/architecture/platform-services.md`.

#![warn(unreachable_pub)]
#![warn(unused_qualifications, rust_2018_idioms)]

// Wired ahead of the code that moves here; drop a line once the crate uses it.
use lumen_i18n as _;

pub mod crash;
pub mod desktop_notify;
pub mod emulator;
mod error;
pub mod http;
pub mod ipc;
pub mod logging;
pub mod mcp;
#[cfg(target_os = "macos")]
pub mod notifier;
pub mod os_ui;
pub mod process;
mod sound;
pub mod telemetry;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
pub mod updater;
pub mod url_scheme;
pub mod version;

pub use error::PlatformError;
pub use sound::NotifySound;
