//! Bots: named, persistent agent teammates with a home folder, memory, schedules and chat
//! connectors (Telegram long polling, Slack Socket Mode, Discord Gateway) that speak the
//! services' own protocols directly.
//!
//! See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unreachable_pub)]
#![warn(unused_qualifications, rust_2018_idioms)]
#![warn(clippy::print_stdout)]

mod backlog;
mod chatlog;
pub use chatlog::{ConversationSummary, one_line, summary as conversation_summary};
pub mod claims;
pub mod cleanup;
pub mod connector;
#[cfg(test)]
mod e2e_tests;
pub mod engine;
#[cfg(any(test, feature = "test-support"))]
pub mod fakes;
pub mod handover;
pub mod home;
pub mod host;
pub mod hub;
mod ids;
pub mod items;
pub mod lease;
pub mod manager;
pub mod mcp;
pub mod memory;
pub mod model;
pub mod owner_approval;
pub mod prwatch;
pub mod rooms;
pub mod runner;
pub mod secrets;
pub mod slack_setup;
pub mod store;
mod template_data;
mod template_skills;
mod template_skills_ko;
pub mod templates;
pub mod tool_oauth;
pub mod webhooks;

pub use claims::{ClaimCheck, Claims};
pub use host::{BotHost, HostDeps};
pub use hub::{AccessRequest, BotEvent, EventKind, Hub, Missed};
pub use items::{Item, ItemComment, ItemStatus, ItemsBoard};
pub use manager::BotManager;
pub use model::{
    Bot, BotAgent, BotMode, BotSchedule, BotScope, ConnectorConfig, ConnectorKind, LookAround,
    PrWatch, SeenPr, WebhookConfig, WebhookProvider,
};
pub use owner_approval::{
    Answered, OpenApproval, Resolution, answer_open_approval, open_approvals,
};
pub use prwatch::{PrEvent, PrEventKind};
pub use rooms::{GroupRoom, RoomStore};
pub use runner::{
    AgentRunner, InstructionComposer, ProviderRunner, RunRequest, recording,
    set_instruction_composer,
};
pub use secrets::{FileSecretStore, MemorySecretStore, SecretStore};
pub use store::BotStore;
