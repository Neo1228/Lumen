//! Standard environment variable names used across Lumen's crates.

/// User's home directory on Unix.
pub const HOME: &str = "HOME";
/// User's home directory on Windows.
pub const USERPROFILE: &str = "USERPROFILE";
/// Executable search path.
pub const PATH: &str = "PATH";
/// Base directory for user data on Linux/XDG systems.
pub const XDG_DATA_HOME: &str = "XDG_DATA_HOME";
/// Time zone override.
pub const TZ: &str = "TZ";
/// Time-zone database directory.
pub const TZDIR: &str = "TZDIR";
/// Host name reported by the OS (sometimes present).
pub const HOSTNAME: &str = "HOSTNAME";
