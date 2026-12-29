//! On-disk session store: schema, journal, backup, removal, checkpoints and the window registry.
//!
//! See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unused_qualifications, rust_2018_idioms, unreachable_pub)]
#![warn(missing_debug_implementations, redundant_imports)]

// Wired ahead of the code that moves here; drop a line once the crate uses it.
use lumen_agent_status as _;
use lumen_companion as _;
use lumen_workspace as _;
