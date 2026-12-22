//! Types shared by the emulator backends, the CLI and the settings pane.

use serde::{Deserialize, Serialize};

/// Which toolchain a device belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    Ios,
    Android,
}

impl Backend {
    /// `iOS` or `Android`, for listings.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ios => "iOS",
            Self::Android => "Android",
        }
    }
}

/// Whether a device is running.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceState {
    Booted,
    Booting,
    Shutdown,
}

impl DeviceState {
    /// Lowercase name, as printed in listings.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Booted => "booted",
            Self::Booting => "booting",
            Self::Shutdown => "shutdown",
        }
    }
}

/// One simulator, AVD or physical device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub backend: Backend,
    /// Simulator UDID, adb serial, or AVD name while it is not running.
    pub id: String,
    pub name: String,
    pub state: DeviceState,
    /// iOS runtime (`iOS 17.2`); Android `emulator`, `device` or `avd`.
    pub detail: String,
    #[serde(rename = "isAvailable")]
    pub available: bool,
}

/// The device a worktree controls.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub backend: Backend,
    /// Simulator UDID or adb serial.
    #[serde(rename = "deviceUdid")]
    pub device: String,
    pub name: String,
}

/// A touch point of a gesture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GesturePoint {
    pub phase: GesturePhase,
    /// 0..1 from the left.
    pub x: f64,
    /// 0..1 from the top.
    pub y: f64,
}

/// Where a gesture point sits in the touch sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GesturePhase {
    Begin,
    Move,
    End,
}

/// Android runtime permission operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionOp {
    Grant,
    Revoke,
    Reset,
}

impl PermissionOp {
    /// Parse `grant`, `revoke` or `reset`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "grant" => Some(Self::Grant),
            "revoke" => Some(Self::Revoke),
            "reset" => Some(Self::Reset),
            _ => None,
        }
    }

    /// The word the command line uses.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Grant => "grant",
            Self::Revoke => "revoke",
            Self::Reset => "reset",
        }
    }
}

/// A failed emulator operation: a stable `code` for scripts and a readable message.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct EmulatorError {
    pub code: &'static str,
    pub message: String,
}

impl EmulatorError {
    pub(crate) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub(crate) fn failed(message: impl Into<String>) -> Self {
        Self::new("emulator_error", message)
    }

    pub(crate) fn unsupported(message: impl Into<String>) -> Self {
        Self::new("emulator_unsupported", message)
    }
}

/// What stops the emulator from being ready, for the settings pane to word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Issue {
    /// Turned off in Settings.
    Disabled,
    /// `xcrun simctl` is missing or fails (no Xcode).
    SimctlUnavailable,
    /// Xcode runs but lists no iOS simulator.
    NoIosSimulators,
    /// No Android SDK or standalone `adb` found.
    AndroidSdkMissing,
    /// `adb` is found but fails.
    AdbUnavailable,
    /// `adb` runs but there is no device and no AVD.
    NoAndroidDevices,
}

/// The state of both toolchains.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Availability {
    /// At least one platform lists a device.
    pub available: bool,
    pub devices: Vec<Device>,
    /// The first reason nothing works, when `available` is false.
    pub issue: Option<Issue>,
    /// Raw tool output behind the issue, for the details line.
    pub detail: String,
    /// Where the Android SDK was found.
    pub sdk_path: Option<String>,
}
