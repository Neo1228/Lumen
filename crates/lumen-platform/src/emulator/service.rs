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

    fn list_ios(&self) -> Result<Vec<Device>, EmulatorError> {
        let out = self.simctl(&ios::list_args(), LIST_TIMEOUT)?;
        if !out.ok() {
            let message = out.message();
            let lower = message.to_ascii_lowercase();
            return Err(
                if lower.contains("unable to find utility")
                    || lower.contains("not a developer tool")
                {
                    simctl_missing(&message)
                } else {
                    EmulatorError::failed(format!("xcrun simctl list failed: {message}"))
                },
            );
        }
        ios::parse_devices(&out.stdout)
    }

    fn list_android(&self) -> Result<Vec<Device>, EmulatorError> {
        let Some(sdk) = &self.sdk else {
            return Ok(Vec::new());
        };
        let out = self.adb_run(&["devices".to_owned(), "-l".to_owned()], LIST_TIMEOUT)?;
        ensure_ok(&out, "adb devices")
            .map_err(|err| EmulatorError::new("emulator_unavailable", err.message))?;
        let running = android::parse_adb_devices(&out.stdout);
        let mut names: Vec<(String, String)> = Vec::new();
        for device in running
            .iter()
            .filter(|d| d.state == "device" && d.is_emulator())
        {
            let args = vec![
                "-s".to_owned(),
                device.serial.clone(),
                "emu".to_owned(),
                "avd".to_owned(),
                "name".to_owned(),
            ];
            if let Ok(reply) = self.adb_run(&args, TOOL_TIMEOUT)
                && let Some(name) = android::first_status_free_line(&reply.stdout)
            {
                names.push((device.serial.clone(), name));
            }
        }
        let avds = match &sdk.emulator {
            Some(emulator) => self
                .run(emulator, &["-list-avds".to_owned()], LIST_TIMEOUT)
                .map(|out| android::parse_avd_list(&out.stdout))
                .unwrap_or_default(),
            None => Vec::new(),
        };
        Ok(android::merge_devices(&running, &names, &avds))
    }

    /// Every simulator, device and AVD. A toolchain that fails is skipped while the other one has
    /// results; the error is returned only when nothing can be listed.
    ///
    /// # Errors
    /// `emulator_disabled`, or the first toolchain error when no device could be listed.
    pub fn devices(&self) -> Result<Vec<Device>, EmulatorError> {
        self.ensure_enabled()?;
        let mut devices = Vec::new();
        let mut first_error = None;
        if self.os == "macos" {
            match self.list_ios() {
                Ok(list) => devices.extend(list),
                Err(err) => first_error = Some(err),
            }
        }
        match self.list_android() {
            Ok(list) => devices.extend(list),
            Err(err) => {
                first_error.get_or_insert(err);
            }
        }
        match (devices.is_empty(), first_error) {
            (true, Some(err)) => Err(err),
            _ => Ok(devices),
        }
    }

    /// What the settings pane shows. Starts no tool while the emulator is turned off.
    #[must_use]
    pub fn availability(&self) -> Availability {
        if !self.settings.enabled {
            return Availability {
                available: false,
                devices: Vec::new(),
                issue: Some(Issue::Disabled),
                detail: String::new(),
                sdk_path: None,
            };
        }
        let mut devices = Vec::new();
        let mut issue = None;
        let mut detail = String::new();
        if self.os == "macos" {
            match self.list_ios() {
                Ok(list) if list.is_empty() => issue = Some(Issue::NoIosSimulators),
                Ok(list) => devices.extend(list),
                Err(err) => {
                    detail = err.message.clone();
                    issue = Some(Issue::SimctlUnavailable);
                }
            }
        }
        let sdk_path = self.sdk.as_ref().map(|sdk| {
            sdk.root.as_ref().map_or_else(
                || sdk.adb.clone(),
                |root| root.to_string_lossy().into_owned(),
            )
        });
        match self.list_android() {
            Ok(list) if list.is_empty() => {
                if self.sdk.is_none() {
                    issue.get_or_insert(Issue::AndroidSdkMissing);
                } else {
                    issue.get_or_insert(Issue::NoAndroidDevices);
                }
            }
            Ok(list) => devices.extend(list),
            Err(err) => {
                if detail.is_empty() {
                    detail = err.message;
                }
                issue.get_or_insert(Issue::AdbUnavailable);
            }
        }
        let available = !devices.is_empty();
        Availability {
            available,
            devices,
            issue: if available { None } else { issue },
            detail,
            sdk_path,
        }
    }

    // ---- sessions -------------------------------------------------------------------------

    /// The sessions attached to `worktree`, or to every worktree when it is `None`.
    #[must_use]
    pub fn sessions(&self, worktree: Option<&str>) -> Vec<(String, Session)> {
        let state = StateFile::load(&self.data_dir);
        state
            .sessions
            .into_iter()
            .filter(|(key, _)| worktree.is_none_or(|wanted| wanted == key))
            .collect()
    }

    fn pick_named(devices: &[Device], wanted: &str) -> Result<Device, EmulatorError> {
        let lower = wanted.to_lowercase();
        let by = |pred: &dyn Fn(&Device) -> bool| -> Vec<&Device> {
            devices.iter().filter(|d| pred(d)).collect()
        };
        let exact = by(&|d| d.id == wanted || d.name.to_lowercase() == lower);
        // A name can match a booted device and its stopped twin; prefer the running one.
        let pick = |list: Vec<&Device>| -> Option<Device> {
            list.iter()
                .find(|d| d.state == DeviceState::Booted)
                .or_else(|| list.first())
                .map(|d| (*d).clone())
        };
        if let Some(found) = pick(exact) {
            return Ok(found);
        }
        let partial = by(&|d| d.name.to_lowercase().contains(&lower));
        let names: Vec<&str> = partial.iter().map(|d| d.name.as_str()).collect();
        let distinct = {
            let mut sorted = names.clone();
            sorted.sort_unstable();
            sorted.dedup();
            sorted.len()
        };
        if distinct == 1
            && let Some(found) = pick(partial)
        {
            return Ok(found);
        }
        let hint = if distinct > 1 {
            format!(" It matches several devices: {}.", names.join(", "))
        } else {
            String::new()
        };
        Err(EmulatorError::new(
            "emulator_device_not_found",
            format!("No emulator device matches \"{wanted}\". Run `lumen emulator devices`.{hint}"),
        ))
    }

    /// The device an attach without a name picks: the worktree's current one while it still
    /// runs, then the opening mode (last used, ask, specific), then a running iPhone, any
    /// running device, an available iPhone, any device.
    fn choose_default(
        &self,
        devices: &[Device],
        worktree: &str,
        state: &StateFile,
    ) -> Result<Device, EmulatorError> {
        if let Some(current) = state.session(worktree)
            && let Some(device) = devices
                .iter()
                .find(|d| d.id == current.device && d.state == DeviceState::Booted)
        {
            return Ok(device.clone());
        }
        match self.settings.opening {
            OpeningMode::Ask => {
                let names: Vec<String> = devices.iter().map(|d| d.name.clone()).collect();
                return Err(EmulatorError::new(
                    "emulator_selection_required",
                    format!(
                        "Opening is set to \"Ask every time\": name a device with `lumen emulator attach <device>`. Devices: {}.",
                        if names.is_empty() {
                            "none found".to_owned()
                        } else {
                            names.join(", ")
                        }
                    ),
                ));
            }
            OpeningMode::Specific => {
                if self.settings.default_device.trim().is_empty() {
                    return Err(EmulatorError::new(
                        "emulator_selection_required",
                        "Opening is set to \"Specific device\" but none is chosen. Pick one in Settings > Mobile.",
                    ));
                }
                return Self::pick_named(devices, self.settings.default_device.trim());
            }
            OpeningMode::LastUsed => {
                if let Some(recent) = state.recent.iter().find_map(|recent| {
                    devices.iter().find(|d| {
                        d.available
                            && d.backend == recent.backend
                            && (d.id == recent.id || d.name == recent.id)
                    })
                }) {
                    return Ok(recent.clone());
                }
            }
        }
        let is_iphone = |d: &Device| d.backend == Backend::Ios && d.name.contains("iPhone");
        let available: Vec<&Device> = devices.iter().filter(|d| d.available).collect();
        let booted: Vec<&Device> = available
            .iter()
            .copied()
            .filter(|d| d.state == DeviceState::Booted)
            .collect();
        booted
            .iter()
            .copied()
            .find(|d| is_iphone(d))
            .or_else(|| booted.first().copied())
            .or_else(|| available.iter().copied().find(|d| is_iphone(d)))
            .or_else(|| available.first().copied())
            .cloned()
            .ok_or_else(|| {
                EmulatorError::new(
                    "emulator_device_not_found",
                    "No emulator devices found. Create a simulator in Xcode or an AVD in Android Studio.",
                )
            })
    }

    /// Make a device the active one for `worktree`, starting it when it is not running.
    ///
    /// # Errors
    /// Disabled, device not found, boot failure or boot timeout.
    pub fn attach(
        &self,
        device: Option<&str>,
        worktree: &str,
        focus: bool,
    ) -> Result<Session, EmulatorError> {
        self.ensure_enabled()?;
        let devices = self.devices()?;
        let mut state = StateFile::load(&self.data_dir);
        let chosen = match device.map(str::trim).filter(|d| !d.is_empty()) {
            Some(wanted) => Self::pick_named(&devices, wanted)?,
            None => self.choose_default(&devices, worktree, &state)?,
        };
        if !chosen.available {
            return Err(EmulatorError::new(
                "emulator_device_not_found",
                format!("{} is not available on this Mac.", chosen.name),
            ));
        }
        let live = match chosen.backend {
            Backend::Ios => self.boot_ios(&chosen)?,
            Backend::Android => self.boot_android(&chosen)?,
        };
        if focus && live.backend == Backend::Ios {
            // Brings the Simulator window forward on this device.
            let args = [
                "-a".to_owned(),
                "Simulator".to_owned(),
                "--args".to_owned(),
                "-CurrentDeviceUDID".to_owned(),
                live.id.clone(),
            ];
            let _ = self.run("open", &args, TOOL_TIMEOUT);
        }
        let session = Session {
            backend: live.backend,
            device: live.id.clone(),
            name: live.name.clone(),
        };
        state.set_session(worktree, session.clone());
        state.remember(Recent {
            backend: live.backend,
            id: if live.backend == Backend::Android && live.id.starts_with("emulator-") {
                live.name.clone()
            } else {
                live.id.clone()
            },
            name: live.name.clone(),
        });
        state.save(&self.data_dir).map_err(EmulatorError::failed)?;
        Ok(session)
    }

    fn boot_ios(&self, device: &Device) -> Result<Live, EmulatorError> {
        if device.state != DeviceState::Booted {
            // `bootstatus -b` boots the device when needed and waits until it has finished.
            let args = ["simctl", "bootstatus", device.id.as_str(), "-b"].map(str::to_owned);
            let out = self.simctl(&args, self.ios_boot_timeout)?;
            if out.timed_out {
                return Err(EmulatorError::new(
                    "emulator_helper_failed",
                    format!("{} did not finish booting in time.", device.name),
                ));
            }
            if !out.ok() && !out.message().to_ascii_lowercase().contains("booted") {
                return Err(EmulatorError::failed(format!(
                    "Could not boot {}: {}",
                    device.name,
                    out.message()
                )));
            }
        }
        Ok(Live {
            backend: Backend::Ios,
            id: device.id.clone(),
            name: device.name.clone(),
        })
    }

    fn adb_devices(&self) -> Result<Vec<AdbDevice>, EmulatorError> {
        let out = self.adb_run(&["devices".to_owned(), "-l".to_owned()], LIST_TIMEOUT)?;
        ensure_ok(&out, "adb devices")?;
        Ok(android::parse_adb_devices(&out.stdout))
    }

    fn avd_name(&self, serial: &str) -> Option<String> {
        let args = ["-s", serial, "emu", "avd", "name"].map(str::to_owned);
        self.adb_run(&args, TOOL_TIMEOUT)
            .ok()
            .and_then(|out| android::first_status_free_line(&out.stdout))
    }

    fn boot_completed(&self, serial: &str) -> bool {
        let args = android::shell(serial, &["getprop", "sys.boot_completed"]);
        self.adb_run(&args, TOOL_TIMEOUT)
            .is_ok_and(|out| out.stdout.trim() == "1")
    }

    fn boot_android(&self, device: &Device) -> Result<Live, EmulatorError> {
        if device.state == DeviceState::Booted {
            return Ok(Live {
                backend: Backend::Android,
                id: device.id.clone(),
                name: device.name.clone(),
            });
        }
        let emulator = self
            .sdk
            .as_ref()
            .and_then(|sdk| sdk.emulator.clone())
            .ok_or_else(|| {
                EmulatorError::new(
                    "emulator_unavailable",
                    "The SDK emulator package is not installed, so an AVD cannot be started.",
                )
            })?;
        let known: Vec<String> = self.adb_devices()?.into_iter().map(|d| d.serial).collect();
        self.runner
            .spawn_detached(&emulator, &["-avd".to_owned(), device.id.clone()])
            .map_err(|err| {
                EmulatorError::failed(format!("Could not start {}: {err}", device.name))
            })?;
        let deadline = Instant::now() + self.avd_boot_timeout;
        while Instant::now() < deadline {
            for fresh in self
                .adb_devices()?
                .into_iter()
                .filter(|d| d.is_emulator() && d.state == "device" && !known.contains(&d.serial))
            {
                if self.avd_name(&fresh.serial).as_deref() == Some(device.id.as_str())
                    && self.boot_completed(&fresh.serial)
                {
                    return Ok(Live {
                        backend: Backend::Android,
                        id: fresh.serial,
                        name: device.name.clone(),
                    });
                }
            }
            std::thread::sleep(self.boot_poll);
        }
        Err(EmulatorError::new(
            "emulator_helper_failed",
            format!("{} did not finish booting in time.", device.name),
        ))
    }

    // ---- resolving a target ---------------------------------------------------------------

    fn live_devices(&self) -> Result<Vec<Device>, EmulatorError> {
        Ok(self
            .devices()?
            .into_iter()
            .filter(|d| d.state == DeviceState::Booted)
            .collect())
    }

    fn resolve(&self, target: &Target<'_>) -> Result<Live, EmulatorError> {
        self.ensure_enabled()?;
        let running = self.live_devices()?;
        let state = StateFile::load(&self.data_dir);
        let wanted = match target.device.map(str::trim).filter(|d| !d.is_empty()) {
            Some(wanted) => wanted.to_owned(),
            None => match state.session(target.worktree) {
                Some(session) => session.device.clone(),
                None => {
                    return Err(EmulatorError::new(
                        "emulator_no_active",
                        "No emulator is attached to this worktree. Run `lumen emulator attach <device>` first.",
                    ));
                }
            },
        };
        let found = running
            .iter()
            .find(|d| d.id == wanted || d.name.eq_ignore_ascii_case(&wanted))
            .ok_or_else(|| {
                EmulatorError::new(
                    "emulator_device_not_found",
                    format!("\"{wanted}\" is not running. Run `lumen emulator attach {wanted}`."),
                )
            })?;
        Ok(Live {
            backend: found.backend,
            id: found.id.clone(),
            name: found.name.clone(),
        })
    }

    fn screen_size(&self, serial: &str) -> Result<(u32, u32), EmulatorError> {
        let out = self.adb_run(&android::shell(serial, &["wm", "size"]), TOOL_TIMEOUT)?;
        ensure_ok(&out, "adb wm size")?;
        android::parse_wm_size(&out.stdout)
            .ok_or_else(|| EmulatorError::failed("Could not read the device screen size."))
    }

    fn shell_ok(&self, serial: &str, command: &[&str], what: &str) -> Result<(), EmulatorError> {
        let out = self.adb_run(&android::shell(serial, command), TOOL_TIMEOUT)?;
        ensure_ok(&out, what)
    }

    // ---- input ----------------------------------------------------------------------------

    /// Tap at normalised coordinates (0..1, top-left origin).
    ///
    /// # Errors
    /// Out-of-range coordinates, no target, iOS, or an `adb` failure.
    pub fn tap(&self, target: &Target<'_>, x: f64, y: f64) -> Result<(), EmulatorError> {
        check_unit(x, "x")?;
        check_unit(y, "y")?;
        let live = self.resolve(target)?;
        if live.backend == Backend::Ios {
            return Err(ios::unsupported_input("Tapping"));
        }
        let size = self.screen_size(&live.id)?;
        let (px, py) = (android::to_pixel(x, size.0), android::to_pixel(y, size.1));
        self.shell_ok(
            &live.id,
            &["input", "tap", &px.to_string(), &py.to_string()],
            "adb tap",
        )
    }

    /// Type text (Android: US ASCII on one line).
    ///
    /// # Errors
    /// No target, iOS, text `adb` cannot type, or an `adb` failure.
    pub fn type_text(&self, target: &Target<'_>, text: &str) -> Result<(), EmulatorError> {
        let live = self.resolve(target)?;
        self.type_into(&live, text)
    }

    /// The running device `target` names, for repeated screen and input calls.
    ///
    /// # Errors
    /// Disabled, or no such running device.
    pub fn connect(&self, target: &Target<'_>) -> Result<Live, EmulatorError> {
        self.resolve(target)
    }

    /// What the device's screen shows, as PNG bytes.
    ///
    /// # Errors
    /// A failing tool, or a picture that cannot be read back.
    pub fn screenshot(&self, live: &Live) -> Result<Vec<u8>, EmulatorError> {
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let file = self.data_dir.join(format!(
            "emulator-screen-{}-{}.png",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&self.data_dir).map_err(|err| {
            EmulatorError::failed(format!("cannot create the data folder: {err}"))
        })?;
        let target = file.to_string_lossy().into_owned();
        let taken = match live.backend {
            Backend::Ios => {
                let args = [
                    "simctl",
                    "io",
                    &live.id,
                    "screenshot",
                    "--type=png",
                    &target,
                ]
                .map(str::to_owned);
                let out = self.simctl(&args, TOOL_TIMEOUT)?;
                ensure_ok(&out, "simctl screenshot")
            }
            Backend::Android => self
                .shell_ok(
                    &live.id,
                    &["screencap", "-p", REMOTE_SCREEN],
                    "adb screencap",
                )
                .and_then(|()| {
                    let args = ["-s", &live.id, "pull", REMOTE_SCREEN, &target].map(str::to_owned);
                    let out = self.adb_run(&args, TOOL_TIMEOUT)?;
                    ensure_ok(&out, "adb pull")
                }),
        };
        let bytes = taken.and_then(|()| read_screen(&file));
        let _ = std::fs::remove_file(&file);
        bytes
    }

    /// Tap a pixel of the screen as [`Self::screenshot`] shows it.
    ///
    /// # Errors
    /// iOS, or an `adb` failure.
    pub fn tap_on(&self, live: &Live, px: u32, py: u32) -> Result<(), EmulatorError> {
        if live.backend == Backend::Ios {
            return Err(ios::unsupported_input("Tapping"));
        }
        self.shell_ok(
            &live.id,
            &["input", "tap", &px.to_string(), &py.to_string()],
            "adb tap",
        )
    }

    /// Type text into a connected device.
    ///
    /// # Errors
    /// iOS, text `adb` cannot type, or an `adb` failure.
    pub fn type_into(&self, live: &Live, text: &str) -> Result<(), EmulatorError> {
        if live.backend == Backend::Ios {
            return Err(ios::unsupported_input("Typing"));
        }
        for chunk in android::text_chunks(text)? {
            self.shell_ok(
                &live.id,
                &["input", "text", &android::shell_quote(&chunk)],
                "adb type",
            )?;
        }
        Ok(())
    }

    /// A multi-point gesture, reduced to a straight swipe from its first to its last point.
    ///
    /// # Errors
    /// Fewer than two points, no begin or end point, no target, iOS, or an `adb` failure.
    pub fn gesture(
        &self,
        target: &Target<'_>,
        points: &[GesturePoint],
    ) -> Result<(), EmulatorError> {
        if points.len() < 2 {
            return Err(EmulatorError::failed(
                "A gesture needs at least two points.",
            ));
        }
        for point in points {
            check_unit(point.x, "x")?;
            check_unit(point.y, "y")?;
        }
        let live = self.resolve(target)?;
        if live.backend == Backend::Ios {
            return Err(ios::unsupported_input("Gestures"));
        }
        let size = self.screen_size(&live.id)?;
        let args = android::swipe_args(&live.id, points, size).ok_or_else(|| {
            EmulatorError::failed("A gesture starts with a begin point and ends with an end point.")
        })?;
        let out = self.adb_run(&args, TOOL_TIMEOUT)?;
        ensure_ok(&out, "adb swipe")
    }

    /// A hardware or navigation button.
    ///
    /// # Errors
    /// Unknown button, no target, iOS, or an `adb` failure.
    pub fn button(&self, target: &Target<'_>, name: &str) -> Result<(), EmulatorError> {
        let live = self.resolve(target)?;
        self.press_on(&live, name)
    }

    /// A hardware or navigation button of a connected device.
    ///
    /// # Errors
    /// iOS, an unknown button, or an `adb` failure.
    pub fn press_on(&self, live: &Live, name: &str) -> Result<(), EmulatorError> {
        if live.backend == Backend::Ios {
            return Err(ios::unsupported_input("Pressing a button"));
        }
        let code = android::button_keycode(name.trim())?;
        self.shell_ok(
            &live.id,
            &["input", "keyevent", &code.to_string()],
            "adb button",
        )
    }

    /// Lock the screen to an orientation: `portrait`, `landscape_left`, `portrait_upside_down`
    /// or `landscape_right`.
    ///
    /// # Errors
    /// No target, iOS, or an `adb` failure.
    pub fn rotate(&self, target: &Target<'_>, orientation: &str) -> Result<(), EmulatorError> {
        let live = self.resolve(target)?;
        if live.backend == Backend::Ios {
            return Err(ios::unsupported_input("Rotation"));
        }
        self.shell_ok(
            &live.id,
            &["settings", "put", "system", "accelerometer_rotation", "0"],
            "adb rotate",
        )?;
        let rotation = android::rotation_of(orientation.trim()).to_string();
        self.shell_ok(
            &live.id,
            &["settings", "put", "system", "user_rotation", &rotation],
            "adb rotate",
        )
    }

    /// Run a raw command: `adb shell <command>` on Android, an allow-listed `simctl` verb on iOS.
    ///
    /// # Errors
    /// No target, a refused iOS verb, or a failure of the tool.
    pub fn exec(&self, target: &Target<'_>, command: &str) -> Result<String, EmulatorError> {
        let live = self.resolve(target)?;
        let command = command.trim();
        if command.is_empty() {
            return Err(EmulatorError::failed("exec needs a command"));
        }
        match live.backend {
            Backend::Android => {
                let out = self.adb_run(&android::shell(&live.id, &[command]), TOOL_TIMEOUT)?;
                ensure_ok(&out, "adb exec")?;
                Ok(out.stdout)
            }
            Backend::Ios => {
                let words = ios::split_words(command)?;
                let args = ios::exec_args(&live.id, &words)?;
                let out = self.simctl(&args, TOOL_TIMEOUT)?;
                ensure_ok(&out, "simctl")?;
                Ok(out.stdout)
            }
        }
    }

    // ---- lifecycle ------------------------------------------------------------------------

    /// Forget the attached session. The device keeps running; use [`Self::shutdown`] to stop it.
    ///
    /// # Errors
    /// Disabled, or nothing attached.
    pub fn kill(&self, target: &Target<'_>) -> Result<Session, EmulatorError> {
        self.ensure_enabled()?;
        let mut state = StateFile::load(&self.data_dir);
        let session = match target.device.map(str::trim).filter(|d| !d.is_empty()) {
            Some(wanted) => state
                .sessions
                .values()
                .find(|s| s.device == wanted || s.name.eq_ignore_ascii_case(wanted))
                .cloned(),
            None => state.session(target.worktree).cloned(),
        }
        .ok_or_else(|| {
            EmulatorError::new("emulator_no_active", "No emulator is attached to stop.")
        })?;
        state.drop_device(&session.device);
        state.save(&self.data_dir).map_err(EmulatorError::failed)?;
        Ok(session)
    }

    /// Shut the device down and forget the sessions that used it.
    ///
    /// # Errors
    /// No target or a failure of `simctl shutdown` / `adb emu kill`.
    pub fn shutdown(&self, target: &Target<'_>) -> Result<Session, EmulatorError> {
        let live = self.resolve(target)?;
        match live.backend {
            Backend::Ios => {
                let args = ["simctl", "shutdown", live.id.as_str()].map(str::to_owned);
                let out = self.simctl(&args, TOOL_TIMEOUT)?;
                let message = out.message().to_ascii_lowercase();
                if !out.ok() && !message.contains("current state: shutdown") {
                    ensure_ok(&out, "simctl shutdown")?;
                }
            }
            Backend::Android => {
                let args = ["-s", live.id.as_str(), "emu", "kill"].map(str::to_owned);
                let out = self.adb_run(&args, TOOL_TIMEOUT)?;
                ensure_ok(&out, "adb emu kill")?;
            }
        }
        let mut state = StateFile::load(&self.data_dir);
        state.drop_device(&live.id);
        state.save(&self.data_dir).map_err(EmulatorError::failed)?;
        Ok(Session {
            backend: live.backend,
            device: live.id,
            name: live.name,
        })
    }

    // ---- apps -----------------------------------------------------------------------------

    /// Install an APK (Android) or a simulator `.app` bundle (iOS).
    ///
    /// # Errors
    /// No target, a missing file, or a failed install.
    pub fn install(
        &self,
        target: &Target<'_>,
        path: &str,
        reinstall: bool,
    ) -> Result<(), EmulatorError> {
        let live = self.resolve(target)?;
        if !Path::new(path).exists() {
            return Err(EmulatorError::failed(format!("{path} does not exist.")));
        }
        match live.backend {
            Backend::Android => {
                let mut args = vec!["-s".to_owned(), live.id.clone(), "install".to_owned()];
                if reinstall {
                    args.push("-r".to_owned());
                }
                args.push(path.to_owned());
                let out = self.adb_run(&args, INSTALL_TIMEOUT)?;
                ensure_ok(&out, "adb install")?;
                // `adb install` can exit 0 while printing `Failure [...]`.
                let text = format!("{}{}", out.stdout, out.stderr);
                if text.contains("Failure") || text.contains("Error") {
                    return Err(EmulatorError::failed(format!(
                        "adb install failed: {}",
                        text.trim()
                    )));
                }
                Ok(())
            }
            Backend::Ios => {
                let args = ["simctl", "install", live.id.as_str(), path].map(str::to_owned);
                let out = self.simctl(&args, INSTALL_TIMEOUT)?;
                ensure_ok(&out, "simctl install")
            }
        }
    }

    /// Launch an app by Android package (and activity) or iOS bundle identifier.
    ///
    /// # Errors
    /// No target, a bad identifier, or a failed launch.
    pub fn launch(
        &self,
        target: &Target<'_>,
        package: &str,
        activity: Option<&str>,
    ) -> Result<(), EmulatorError> {
        let live = self.resolve(target)?;
        if !android::valid_identifier(package) {
            return Err(EmulatorError::failed(
                "The package name has characters a package cannot have.",
            ));
        }
        match live.backend {
            Backend::Android => {
                let args = match activity.map(str::trim).filter(|a| !a.is_empty()) {
                    Some(activity) => {
                        if !android::valid_identifier(&activity.replace('$', "")) {
                            return Err(EmulatorError::failed(
                                "The activity name has characters an activity cannot have.",
                            ));
                        }
                        android::start_activity_args(
                            &live.id,
                            &format!("{package}/{activity}"),
                            false,
                        )
                    }
                    None => {
                        let query = self.adb_run(
                            &android::launcher_query_args(&live.id, package),
                            Duration::from_secs(10),
                        );
                        match query
                            .ok()
                            .and_then(|out| android::parse_launcher_activity(&out.stdout, package))
                        {
                            Some(component) => {
                                android::start_activity_args(&live.id, &component, true)
                            }
                            None => android::monkey_args(&live.id, package),
                        }
                    }
                };
                let out = self.adb_run(&args, TOOL_TIMEOUT)?;
                ensure_clean(&out, "adb launch")
            }
            Backend::Ios => {
                if activity.is_some_and(|a| !a.trim().is_empty()) {
                    return Err(EmulatorError::unsupported(
                        "--activity is an Android option.",
                    ));
                }
                let args = ["simctl", "launch", live.id.as_str(), package].map(str::to_owned);
                let out = self.simctl(&args, TOOL_TIMEOUT)?;
                ensure_ok(&out, "simctl launch")
            }
        }
    }

    /// Grant or revoke a runtime permission, or reset them all. On iOS `permission` is a
    /// `simctl privacy` service (`photos`, `location`, …) and `package` the bundle identifier.
    ///
    /// # Errors
    /// No target, a missing argument, or a failure of `pm` / `simctl privacy`.
    pub fn permissions(
        &self,
        target: &Target<'_>,
        op: PermissionOp,
        package: Option<&str>,
        permission: Option<&str>,
    ) -> Result<(), EmulatorError> {
        let live = self.resolve(target)?;
        match live.backend {
            Backend::Android => {
                if op == PermissionOp::Reset {
                    // `reset-permissions` is global and rejects a package.
                    return self.shell_ok(&live.id, &["pm", "reset-permissions"], "adb permission");
                }
                let (Some(package), Some(permission)) = (package, permission) else {
                    return Err(EmulatorError::failed(
                        "grant and revoke need a package and a permission.",
                    ));
                };
                if !android::valid_identifier(package) || !android::valid_identifier(permission) {
                    return Err(EmulatorError::failed(
                        "The package or permission name has characters it cannot have.",
                    ));
                }
                self.shell_ok(
                    &live.id,
                    &["pm", op.word(), package, permission],
                    "adb permission",
                )
            }
            Backend::Ios => {
                let service = permission.unwrap_or("all");
                if !ios::is_privacy_service(service) {
                    return Err(EmulatorError::failed(format!(
                        "`{service}` is not a simctl privacy service."
                    )));
                }
                let mut args = ["simctl", "privacy", live.id.as_str(), op.word(), service]
                    .map(str::to_owned)
                    .to_vec();
                if let Some(bundle) = package {
                    args.push(bundle.to_owned());
                } else if op != PermissionOp::Reset {
                    return Err(EmulatorError::failed(
                        "grant and revoke need an app bundle identifier.",
                    ));
                }
                let out = self.simctl(&args, TOOL_TIMEOUT)?;
                ensure_ok(&out, "simctl privacy")
            }
        }
    }

    // ---- inspection -----------------------------------------------------------------------

    /// The accessibility tree (Android `uiautomator`), frames normalised to 0..1.
    ///
    /// # Errors
    /// No target, iOS, or a failed dump.
    pub fn ax(&self, target: &Target<'_>) -> Result<Value, EmulatorError> {
        let live = self.resolve(target)?;
        if live.backend == Backend::Ios {
            return Err(ios::unsupported_input("The accessibility tree"));
        }
        let dump = android::shell(&live.id, &["uiautomator", "dump", UIAUTOMATOR_DUMP]);
        ensure_clean(&self.adb_run(&dump, TOOL_TIMEOUT)?, "uiautomator dump")?;
        let read = self.adb_run(
            &android::shell(&live.id, &["cat", UIAUTOMATOR_DUMP]),
            TOOL_TIMEOUT,
        )?;
        ensure_ok(&read, "read ui dump")?;
        let size = self.screen_size(&live.id).ok();
        Ok(super::tree::parse_ui_dump(&read.stdout, size))
    }

    /// A one-shot logcat dump (Android), newest `lines` lines.
    ///
    /// # Errors
    /// No target, iOS, or a failed dump.
    pub fn logcat(
        &self,
        target: &Target<'_>,
        lines: Option<u32>,
    ) -> Result<Vec<Value>, EmulatorError> {
        let live = self.resolve(target)?;
        if live.backend == Backend::Ios {
            return Err(ios::unsupported_input("Logcat"));
        }
        let out = self.adb_run(&android::logcat_args(&live.id, lines), TOOL_TIMEOUT)?;
        ensure_ok(&out, "adb logcat")?;
        Ok(out
            .stdout
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(android::parse_logcat_line)
            .collect())
    }

    /// JSON of the session rows `lumen emulator list` prints.
    #[must_use]
    pub fn sessions_json(&self, worktree: Option<&str>) -> Value {
        Value::Array(
            self.sessions(worktree)
                .into_iter()
                .map(|(key, session)| {
                    json!({
                        "worktree": key,
                        "backend": session.backend,
                        "deviceUdid": session.device,
                        "name": session.name,
                    })
                })
                .collect(),
        )
    }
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
