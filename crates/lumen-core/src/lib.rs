//! Lumen foundation: pure text, layout, tab, dock and workbench models plus shared filesystem and git helpers.
//!
//! Its only first-party dependency is the neutral leaf `lumen-common` (process helpers and `ToolStatus`), re-exported as [`proc`]. See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unreachable_pub)]
#![warn(unused_qualifications, rust_2018_idioms)]
#![warn(clippy::print_stdout)]
#![warn(missing_debug_implementations, redundant_imports)]
#![warn(
    clippy::map_err_ignore,
    clippy::clone_on_ref_ptr,
    clippy::allow_attributes_without_reason
)]

pub use lumen_common::guarded;
pub use lumen_common::host;
pub use lumen_common::open_files;
pub use lumen_common::proc;
pub use lumen_common::sandbox;
pub use lumen_common::scratch;
pub use lumen_common::visible;

pub mod branch;
pub mod dock;
pub mod env;
pub mod fsutil;
pub mod git;
pub mod hash;
pub mod jobs;
pub mod layout;
pub mod lenient;
pub mod markdown;
pub mod natural;
pub mod paths;
pub mod prefs;
pub mod pricing;
pub mod program_status;
pub mod qr;
pub mod session;
pub mod shake;
pub mod shutdown;
pub mod tabs;
pub mod text;
pub mod textfield;
pub mod textlines;
pub mod textutil;
pub mod timeutil;
pub mod workbench;
pub mod wsl;
