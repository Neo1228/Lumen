//! Desktop computer use through helper processes.
//!
//! No raw FFI and no `unsafe`: screenshots and input go through small platform helpers
//! (`screencapture`, `osascript`, `cliclick`, `grim`, `import`, `xdotool`, `ydotool`,
//! PowerShell). All axes share one action model, blocked-shortcut tables and policy guards.

#![warn(unused_qualifications, rust_2018_idioms, unreachable_pub)]
#![warn(clippy::print_stdout)]
#![warn(missing_debug_implementations, redundant_imports)]
#![warn(
    clippy::map_err_ignore,
    clippy::clone_on_ref_ptr,
    clippy::allow_attributes_without_reason
)]

mod action;
mod backend;
mod policy;
mod settings;

#[cfg(all(test, unix))]
mod tests;

pub use action::{
    Button, ComputerAction, KeyChord, Modifiers, Region, TargetOs, blocked_shortcut,
    sendkeys_chord,
};
pub use backend::{Computer, ComputerOutput, HelperStatus, PermissionReport};
pub use policy::{
    CoordinateScale, MACOS_ACCESSIBILITY_LINK, MACOS_SCREEN_RECORDING_LINK, PermissionStep,
    PngSize, SCREENSHOT_SECRET_WARNING, png_size, reset_command, permission_steps,
};
pub use settings::{
    DEFAULT_KILL_CHORD, KILL_SWITCH_ENV, KILL_SWITCH_FILE, SETTINGS_FILE, ToolSettings,
    engage_kill_switch, kill_switch_engaged, kill_switch_path, release_kill_switch, write_private,
};
