//! Git reads, the diff model, conflicts and line authorship behind the source-control views.
//!
//! See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unused_qualifications, rust_2018_idioms, unreachable_pub)]
#![warn(missing_debug_implementations, redundant_imports)]

// Wired ahead of the code that moves here; drop a line once the crate uses it.
use lumen_editor as _;
