//! Opt-in telemetry. Off by default and strictly opt-in: nothing is recorded until the user says
//! yes, nothing leaves the machine unless the user also configures an endpoint (Lumen ships none),
//! and every recorded event is visible in a local log with the exact payload preview.
//!
//! The event taxonomy is a closed registry ([`events`]): unknown events, unknown properties and
//! free-form strings are rejected, so no file name, prompt or path can end up in an event.

pub mod consent;
pub mod events;
pub mod store;
pub mod transport;

pub use consent::{Choice, Disabled, Effective, Env};
pub use events::{EVENTS, Event, EventDef, PropKind, validate};
pub use store::{Telemetry, TelemetryView, flush_dir};
