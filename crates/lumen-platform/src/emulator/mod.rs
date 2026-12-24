//! Mobile emulator control: iOS Simulators through `xcrun simctl`, Android devices and AVDs
//! through `adb` and the SDK `emulator`.
//!
//! This is the engine behind the `lumen emulator` commands that coding agents call, and behind the
//! Mobile settings pane (availability, opening mode, default device). Everything goes through a
//! [`Runner`], so the unit tests drive it with scripted tool output and never need an SDK.
//!
//! What each platform can do:
//!
//! | Command | Android (`adb`) | iOS (`simctl`) |
//! |---|---|---|
//! | `devices`, `attach`, `shutdown` | yes | yes (`list`, `bootstatus -b`, `shutdown`) |
//! | `tap`, `type`, `gesture`, `button`, `rotate`, `ax` | yes (`input`, `settings`, `uiautomator`) | no |
//! | `install`, `launch`, `permissions` | APK, `am start`, `pm` | `.app`, `launch`, `privacy` |
//! | `logcat` | yes | no |
//! | `exec` | `adb shell` | allow-listed `simctl` verbs |
//!
//! `simctl` has no touch or keyboard injection (Apple ships none; the reference app drives iOS input
//! through a separate helper), so the iOS rows marked "no" fail with `emulator_unsupported` and say
//! why instead of pretending to work. There is no embedded video stream either: a stream needs the
//! scrcpy server on Android and a framebuffer helper on iOS, neither of which is a plain tool call.

mod android;
mod ios;
mod model;
mod runner;
mod service;
mod settings;
#[cfg(test)]
mod tests;
mod tree;

pub use model::{
    Availability, Backend, Device, DeviceState, EmulatorError, GesturePhase, GesturePoint, Issue,
    PermissionOp, Session,
};
pub use runner::{RunOutput, Runner, SystemRunner};
pub use service::{Emulators, Live, Target};
pub use settings::{EmulatorSettings, OpeningMode, SETTINGS_FILE};
