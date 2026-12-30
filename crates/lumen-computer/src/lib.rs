//! Desktop computer use through helper processes.
//!
//! No raw FFI and no `unsafe`: screenshots and input go through small platform helpers
//! (`screencapture`, `osascript`, `sips`, `lsappinfo`, `open`,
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
#[cfg(any(target_os = "linux", windows))]
mod desktop;
mod guard;
mod helper;
#[cfg(all(test, target_os = "linux"))]
mod linux_live;
#[cfg(target_os = "macos")]
mod mac;
mod mask;
mod policy;
mod settings;
#[cfg(any(windows, test))]
#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "built off Windows only for its tests")
)]
mod windows_hotkey;
#[cfg(target_os = "linux")]
mod x11;

#[cfg(all(test, unix))]
mod tests;

pub use action::{Button, ComputerAction, KeyChord, Modifiers, Region, TargetOs, blocked_shortcut};
pub use backend::{Computer, ComputerOutput, HelperStatus, PermissionReport};
pub use policy::{
    MACOS_ACCESSIBILITY_LINK, MACOS_SCREEN_RECORDING_LINK, Mapping, PermissionStep, PngSize,
    SCREENSHOT_SECRET_WARNING, permission_steps, png_size, reset_command,
};
/// Make `chord` engage the kill switch from any application.
pub fn watch_kill_chord(chord: &str, kill_file: &std::path::Path) -> Result<(), String> {
    let chord = KeyChord::parse(chord)?;
    #[cfg(target_os = "macos")]
    {
        mac::watch_kill_chord(&chord, kill_file)
    }
    #[cfg(windows)]
    {
        windows_hotkey::watch_kill_chord(&chord, kill_file)
    }
    #[cfg(target_os = "linux")]
    {
        let watched = x11::watch_kill_chord(&chord, kill_file);
        // An X grab under XWayland never sees keys typed into Wayland windows.
        if lumen_common::proc::login_env::var_os("WAYLAND_DISPLAY").is_some() {
            return Err("Wayland has no global stop hotkey; run `lumen computer stop`".to_owned());
        }
        watched
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        let _ = (chord, kill_file);
        Err("the global stop hotkey is not available on this system".to_owned())
    }
}

pub use settings::{
    DEFAULT_KILL_CHORD, KILL_SWITCH_ENV, KILL_SWITCH_FILE, SETTINGS_FILE, ToolSettings,
    engage_kill_switch, kill_switch_engaged, kill_switch_path, release_kill_switch, write_private,
};
