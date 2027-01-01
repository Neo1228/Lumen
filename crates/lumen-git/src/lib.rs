//! Git reads, the diff model, conflicts and line authorship behind the source-control views.
//!
//! See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unused_qualifications, rust_2018_idioms, unreachable_pub)]
#![warn(missing_debug_implementations, redundant_imports)]

pub mod authorship;
pub mod conflict;
pub mod diff;
mod error;
pub mod notes;
mod rows;
pub mod scm;
pub mod status;
pub mod uncommitted;

pub use error::{Blocked, GitError, git_command, run_git_in, run_reads_in, run_shell_in};
