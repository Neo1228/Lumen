//! Session-store IO: streamed snapshot encoding and purge scrubbing.
//!
//! See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unused_qualifications, rust_2018_idioms, unreachable_pub)]
#![warn(missing_debug_implementations, redundant_imports)]

pub mod scrub;
pub mod stream;

// Wired ahead of the code that moves here; drop a line once the crate uses it.
use lumen_i18n as _;
