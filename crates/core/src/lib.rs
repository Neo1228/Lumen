//! H-001: deterministic StageText policy and receipt verification.
//!
//! A chain is tamper-evident relative to a previously trusted tip, not a signature.
//! This crate cannot tell whether a filesystem contains the indicated bytes.
mod policy;
mod receipt;
pub use policy::*;
pub use receipt::*;
