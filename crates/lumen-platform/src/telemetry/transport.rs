//! Batch parameters for the optional upload. The HTTP call itself is [`super::Telemetry::flush`]:
//! one `POST` of a JSON document to the endpoint the user configured, never to a default host.

use std::time::Duration;

/// Events per request.
pub const BATCH: usize = 50;
/// Bound for one request.
pub const TIMEOUT: Duration = Duration::from_secs(10);
