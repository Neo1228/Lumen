//! The emulator operations behind `lumen emulator …` and the settings pane.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::android::{self, AdbDevice, Sdk, SdkEnv};
use super::ios;
use super::model::{
    Availability, Backend, Device, DeviceState, EmulatorError, GesturePoint, Issue, PermissionOp,
    Session,
};
use super::runner::{RunOutput, Runner, SystemRunner};
use super::settings::{EmulatorSettings, OpeningMode, Recent, StateFile};

mod apps;
mod devices;
mod input;

const LIST_TIMEOUT: Duration = Duration::from_secs(15);
const TOOL_TIMEOUT: Duration = Duration::from_secs(30);
const INSTALL_TIMEOUT: Duration = Duration::from_secs(180);
const IOS_BOOT_TIMEOUT: Duration = Duration::from_secs(120);
const AVD_BOOT_TIMEOUT: Duration = Duration::from_secs(240);
const BOOT_POLL: Duration = Duration::from_secs(2);
/// Where Android writes the screen before it is copied back.
const REMOTE_SCREEN: &str = "/sdcard/lumen-screen.png";
/// Largest screen picture read back.
const MAX_SCREEN_BYTES: u64 = 24 * 1024 * 1024;
const UIAUTOMATOR_DUMP: &str = "/sdcard/window_dump.xml";

fn read_screen(file: &Path) -> Result<Vec<u8>, EmulatorError> {
    let failed =
        |err: std::io::Error| EmulatorError::failed(format!("cannot read the screen: {err}"));
    let mut bytes = Vec::new();
    std::fs::File::open(file)
        .map_err(failed)?
        .take(MAX_SCREEN_BYTES)
        .read_to_end(&mut bytes)
        .map_err(failed)?;
    Ok(bytes)
}

/// Which device a command acts on.
#[derive(Clone, Copy, Debug, Default)]
pub struct Target<'a> {
    /// `--device`: simulator UDID or name, adb serial or AVD name.
    pub device: Option<&'a str>,
    /// Workspace key the attached session is stored under.
    pub worktree: &'a str,
}

/// A running device a command was resolved to. Hold one to drive a device repeatedly without
/// listing the toolchains before every command.
#[derive(Clone, Debug)]
pub struct Live {
    backend: Backend,
    /// UDID or adb serial.
    id: String,
    name: String,
}

impl Live {
    #[must_use]
    pub const fn backend(&self) -> Backend {
        self.backend
    }
}

/// Emulator control for one data directory.
#[derive(Debug)]
pub struct Emulators {
    runner: Arc<dyn Runner>,
    data_dir: PathBuf,
    settings: EmulatorSettings,
    os: String,
    sdk: Option<Sdk>,
    ios_boot_timeout: Duration,
    avd_boot_timeout: Duration,
    boot_poll: Duration,
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    lumen_core::proc::find_on_path(name, &lumen_common::proc::login_env::var_os("PATH")?)
        .filter(|path| lumen_common::host::allows(path))
}

fn home_dir() -> PathBuf {
    lumen_core::proc::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

fn discover_system_sdk(os: &str) -> Option<Sdk> {
    let home = home_dir();
    android::discover_sdk(&SdkEnv {
        var: &|name| lumen_common::proc::login_env::var(name).ok(),
        home: &home,
        os,
        exists: &|path| path.is_file() && lumen_common::host::allows(path),
        on_path: &find_on_path,
    })
}

fn ensure_ok(out: &RunOutput, what: &str) -> Result<(), EmulatorError> {
    if out.timed_out {
        return Err(EmulatorError::failed(format!("{what} timed out")));
    }
    if out.ok() {
        return Ok(());
    }
    let message = out.message();
    Err(EmulatorError::failed(if message.is_empty() {
        format!("{what} failed")
    } else {
        format!("{what} failed: {message}")
    }))
}

/// `am start` and `uiautomator` report failures on stdout with exit code 0.
fn ensure_clean(out: &RunOutput, what: &str) -> Result<(), EmulatorError> {
    ensure_ok(out, what)?;
    let text = format!("{}{}", out.stdout, out.stderr);
    let lower = text.to_ascii_lowercase();
    if ["error", "exception", "failure"]
        .iter()
        .any(|word| lower.contains(word))
    {
        return Err(EmulatorError::failed(format!(
            "{what} failed: {}",
            text.trim()
        )));
    }
    Ok(())
}

impl Emulators {
    /// Emulator control reading settings from `data_dir` and the tools from this machine.
    #[must_use]
    pub fn new(data_dir: &Path) -> Self {
        let os = std::env::consts::OS;
        Self::with_parts(
            Arc::new(SystemRunner),
            data_dir,
            EmulatorSettings::load(data_dir),
            os,
            discover_system_sdk(os),
        )
    }

    /// Emulator control over a given runner, settings and SDK (tests and tooling).
    #[must_use]
    pub(super) fn with_parts(
        runner: Arc<dyn Runner>,
        data_dir: &Path,
        settings: EmulatorSettings,
        os: &str,
        sdk: Option<Sdk>,
    ) -> Self {
        Self {
            runner,
            data_dir: data_dir.to_path_buf(),
            settings,
            os: os.to_owned(),
            sdk,
            ios_boot_timeout: IOS_BOOT_TIMEOUT,
            avd_boot_timeout: AVD_BOOT_TIMEOUT,
            boot_poll: BOOT_POLL,
        }
    }

    /// Emulator control over a scripted runner and an `adb` at a known path, for tests of other
    /// crates.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn for_tests(runner: Arc<dyn Runner>, data_dir: &Path, settings: EmulatorSettings) -> Self {
        let sdk = Sdk {
            root: None,
            adb: "adb".to_owned(),
            emulator: Some("emulator".to_owned()),
        };
        let mut service = Self::with_parts(runner, data_dir, settings, "macos", Some(sdk));
        service.boot_poll = Duration::from_millis(1);
        service
    }

    /// The settings these operations follow.
    #[must_use]
    pub const fn settings(&self) -> &EmulatorSettings {
        &self.settings
    }

    fn ensure_enabled(&self) -> Result<(), EmulatorError> {
        if self.settings.enabled {
            Ok(())
        } else {
            Err(EmulatorError::new(
                "emulator_disabled",
                "The mobile emulator is turned off. Turn on Settings > Mobile > Enable mobile emulator.",
            ))
        }
    }

    fn run(
        &self,
        program: &str,
        args: &[String],
        timeout: Duration,
    ) -> Result<RunOutput, std::io::Error> {
        self.runner.run(program, args, timeout)
    }

    fn adb(&self) -> Result<&str, EmulatorError> {
        self.sdk.as_ref().map(|sdk| sdk.adb.as_str()).ok_or_else(|| {
            EmulatorError::new(
                "emulator_unavailable",
                "Android SDK not found. Install platform-tools and set ANDROID_HOME, or put adb on PATH.",
            )
        })
    }

    fn adb_run(&self, args: &[String], timeout: Duration) -> Result<RunOutput, EmulatorError> {
        let adb = self.adb()?;
        self.run(adb, args, timeout).map_err(|err| {
            EmulatorError::new(
                "emulator_unavailable",
                format!("adb could not start: {err}"),
            )
        })
    }

    fn simctl(&self, args: &[String], timeout: Duration) -> Result<RunOutput, EmulatorError> {
        if self.os != "macos" {
            return Err(EmulatorError::new(
                "emulator_unavailable",
                "The iOS Simulator needs macOS with Xcode.",
            ));
        }
        self.run("xcrun", args, timeout)
            .map_err(|err| simctl_missing(&err.to_string()))
    }

    // ---- inventory ------------------------------------------------------------------------

    // ---- sessions -------------------------------------------------------------------------

    // ---- resolving a target ---------------------------------------------------------------

    // ---- input ----------------------------------------------------------------------------

    // ---- lifecycle ------------------------------------------------------------------------

    // ---- apps -----------------------------------------------------------------------------

    // ---- inspection -----------------------------------------------------------------------
}

fn check_unit(value: f64, name: &str) -> Result<(), EmulatorError> {
    if (0.0..=1.0).contains(&value) {
        Ok(())
    } else {
        Err(EmulatorError::failed(format!(
            "{name} must be between 0 and 1"
        )))
    }
}

fn simctl_missing(detail: &str) -> EmulatorError {
    EmulatorError::new(
        "emulator_simctl_unavailable",
        format!(
            "xcrun simctl is not available. Install Xcode, open it once, and run `xcode-select --install`.{}",
            if detail.trim().is_empty() {
                String::new()
            } else {
                format!(" ({})", detail.trim())
            }
        ),
    )
}
