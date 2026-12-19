//! Bots: named, persistent agent teammates with a home folder, memory, schedules and chat
//! connectors (Telegram long polling, Slack Socket Mode, Discord Gateway) that speak the
//! services' own protocols directly.
//!
//! See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unreachable_pub)]
#![warn(unused_qualifications, rust_2018_idioms)]
#![warn(clippy::print_stdout)]

mod chatlog;
pub mod connector;
#[cfg(test)]
mod e2e_tests;
pub mod engine;
#[cfg(any(test, feature = "test-support"))]
pub mod fakes;
pub mod home;
pub mod host;
pub mod hub;
mod ids;
pub mod manager;
pub mod memory;
pub mod model;
pub mod runner;
pub mod secrets;
pub mod store;
mod template_data;
mod template_skills;
pub mod templates;

pub use host::{BotHost, HostDeps};
pub use hub::{AccessRequest, BotEvent, EventKind, Hub};
pub use manager::BotManager;
pub use model::{Bot, BotAgent, BotMode, BotSchedule, BotScope, ConnectorConfig, ConnectorKind};
pub use runner::{AgentRunner, ProviderRunner, RunRequest};
pub use secrets::{FileSecretStore, MemorySecretStore, SecretStore};
pub use store::BotStore;
