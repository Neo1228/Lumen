//! Bots: named, persistent agent teammates with a home folder, memory, schedules and chat
//! connectors (Telegram long polling, Slack Socket Mode, Discord Gateway) that speak the
//! services' own protocols directly.
//!
//! See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unreachable_pub)]
#![warn(unused_qualifications, rust_2018_idioms)]
#![warn(clippy::print_stdout)]

pub mod home;
mod ids;
pub mod memory;
pub mod model;
pub mod secrets;
pub mod store;
mod template_data;
mod template_skills;
pub mod templates;

pub use model::{Bot, BotAgent, BotMode, BotSchedule, BotScope, ConnectorConfig, ConnectorKind};
pub use secrets::{FileSecretStore, MemorySecretStore, SecretStore};
pub use store::BotStore;
