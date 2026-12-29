//! Screenshots, input and application focus for each OS.
//!
//! macOS posts Quartz events and captures in process; Linux and Windows use the `desktop`
//! module (`enigo` and `xcap`). The few helper programs still used run with argv arrays and a
//! time limit, never through a shell.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
use crate::action::KeyChord;
use crate::action::{ComputerAction, Region, TargetOs, blocked_shortcut};
use crate::helper::{Finished, run_bounded};
use crate::policy::{
    Mapping, PngSize, parse_bounds, permission_steps, png_size, screencapture_region,
};

mod apps;
mod capture;
mod input;

/// Longest one helper process may run.
const HELPER_TIMEOUT: Duration = Duration::from_secs(20);
/// Longest wait for an activated application to come to the front.
const ACTIVATE_WAIT: Duration = Duration::from_secs(3);
/// Long edge of the screenshot handed to the model, in pixels.
const MAX_SHOT_EDGE: u32 = 1440;
/// A larger JPEG is encoded again at a lower quality.
const SHOT_BYTE_BUDGET: usize = 600 * 1024;

/// Result of one computer-use action.
#[derive(Clone, Debug)]
pub struct ComputerOutput {
    /// One-line description for the agent tool result.
    pub text: String,
    /// Encoded image for screenshot actions.
    pub image: Option<Vec<u8>>,
    /// MIME type of `image`.
    pub mime: &'static str,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// How pixels of `image` map to screen coordinates.
    pub mapping: Mapping,
    /// Helper programs used, in order.
    pub used: Vec<String>,
}

/// Which helper programs are present for an OS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelperStatus {
    pub name: &'static str,
    pub found: bool,
}

/// Permission and helper readiness report shown in settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionReport {
    pub os: TargetOs,
    pub helpers: Vec<HelperStatus>,
    /// macOS Accessibility grant (`None` when it could not be queried).
    pub accessibility: Option<bool>,
    pub steps: Vec<crate::policy::PermissionStep>,
}

/// Desktop controller for one OS using helper processes.
#[derive(Clone, Debug)]
pub struct Computer {
    os: TargetOs,
    path: Option<OsString>,
    kill_file: Option<PathBuf>,
    cancel: Option<Arc<AtomicBool>>,
    target: Option<String>,
    timeout: Duration,
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_image_path(extension: &str) -> PathBuf {
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "lumen-computer-{}-{seq}.{extension}",
        std::process::id()
    ))
}

/// Keyboard layouts whose letter keys sit where a US keyboard has them.
#[cfg(any(target_os = "macos", all(test, unix)))]
pub(crate) fn is_qwerty(layout: &str) -> bool {
    let name = layout.rsplit('.').next().unwrap_or(layout);
    [
        "US",
        "ABC",
        "USExtended",
        "USInternational-PC",
        "British",
        "British-PC",
        "Australian",
        "Canadian",
        "2SetHangul",
        "3SetHangul",
        "390Hangul",
    ]
    .contains(&name)
}

/// An application as the system describes it.
struct FrontApp {
    name: String,
    bundle_id: String,
    /// Bundle and executable file names, which stay the same whatever the system language.
    files: Vec<String>,
}

impl FrontApp {
    fn parse(info: &str) -> Self {
        let quoted = |text: &str| text.split('"').nth(1).unwrap_or_default().to_owned();
        Self {
            name: info.lines().next().map(quoted).unwrap_or_default(),
            bundle_id: info
                .lines()
                .find_map(|line| line.trim().strip_prefix("bundleID="))
                .map(quoted)
                .unwrap_or_default(),
            files: info
                .lines()
                .filter_map(|line| {
                    let line = line.trim();
                    line.strip_prefix("bundle path=")
                        .or_else(|| line.strip_prefix("executable path="))
                })
                .filter_map(|rest| {
                    Path::new(&quoted(rest))
                        .file_stem()?
                        .to_str()
                        .map(str::to_owned)
                })
                .collect(),
        }
    }

    fn named(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            bundle_id: String::new(),
            files: Vec::new(),
        }
    }

    fn is(&self, app: &str) -> bool {
        let app = app.trim();
        let app = app.strip_suffix(".app").unwrap_or(app);
        !app.is_empty()
            && std::iter::once(&self.name)
                .chain([&self.bundle_id])
                .chain(&self.files)
                .any(|name| name.eq_ignore_ascii_case(app))
    }
}

const OSA_GLOBAL_BOUNDS: &str = "tell application \"Finder\" to get bounds of window of desktop";
const OSA_ACCESSIBILITY: &str = "tell application \"System Events\" to get UI elements enabled";

/// Windows has no in-process call for this that needs no unsafe code.
const PS_ACTIVATE: &str = r#"
$window = Get-Process -Name $env:LUMEN_COMPUTER_APP -ErrorAction Stop | Where-Object MainWindowHandle -ne 0 | Select-Object -First 1
if (-not $window) { throw "no window for $env:LUMEN_COMPUTER_APP" }
(New-Object -ComObject WScript.Shell).AppActivate($window.Id) | Out-Null
"#;

/// Model APIs cut images into square patches and shrink anything with more of them than this
/// before the model sees it, which would silently move every coordinate it answers with.
const MAX_SHOT_PATCHES: u32 = 1568;
const PATCH_PIXELS: u32 = 28;

/// Image size whose long edge is `wanted`, never above the capture or [`MAX_SHOT_EDGE`], and
/// within [`MAX_SHOT_PATCHES`].
fn shot_size(width: u32, height: u32, wanted: u32) -> (u32, u32) {
    let longest = width.max(height).max(1);
    let mut edge = wanted.clamp(1, longest.min(MAX_SHOT_EDGE));
    loop {
        let ratio = f64::from(edge) / f64::from(longest);
        let scaled = |side: u32| (f64::from(side) * ratio).round().max(1.0) as u32;
        let (w, h) = (scaled(width), scaled(height));
        if edge <= 1 || w.div_ceil(PATCH_PIXELS) * h.div_ceil(PATCH_PIXELS) <= MAX_SHOT_PATCHES {
            return (w, h);
        }
        edge -= 1;
    }
}

#[cfg(any(target_os = "linux", windows))]
fn encode_png(rgb: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(rgb))
        .map_err(|err| format!("screenshot encoding: {err}"))?;
    Ok(bytes)
}

struct RunOutput {
    stdout: String,
}

struct Shot {
    bytes: Vec<u8>,
    mime: &'static str,
    width: u32,
    height: u32,
    mapping: Mapping,
}

impl Computer {
    pub fn new(os: TargetOs) -> Self {
        Self {
            os,
            path: None,
            kill_file: None,
            cancel: None,
            target: None,
            timeout: HELPER_TIMEOUT,
        }
    }

    /// Use `path` instead of the inherited `PATH` when locating helpers.
    #[must_use]
    pub fn with_path(mut self, path: OsString) -> Self {
        self.path = Some(path);
        self
    }

    /// Refuse every action while `kill_file` exists.
    #[must_use]
    pub fn with_kill_file(mut self, kill_file: PathBuf) -> Self {
        self.kill_file = Some(kill_file);
        self
    }

    /// Stop running helpers and gestures once `cancel` is set.
    #[must_use]
    pub fn with_cancel(mut self, cancel: Arc<AtomicBool>) -> Self {
        self.cancel = Some(cancel);
        self
    }

    /// Application that macOS input must reach (set by [`ComputerAction::Activate`]).
    #[must_use]
    pub fn with_target(mut self, target: Option<String>) -> Self {
        self.target = target;
        self
    }

    /// Time limit for one helper process.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Why the current action has to stop now, when it does.
    fn stopped(&self) -> Option<String> {
        if self.kill_file.as_ref().is_some_and(|path| path.exists()) {
            return Some(
                "computer use is stopped by the kill switch; release it in Settings > Browser & computer use"
                    .to_owned(),
            );
        }
        self.cancel
            .as_ref()
            .is_some_and(|cancel| cancel.load(Ordering::Relaxed))
            .then(|| "computer use was cancelled".to_owned())
    }

    pub fn os(&self) -> TargetOs {
        self.os
    }

    fn search_dirs(&self) -> Vec<PathBuf> {
        let raw = match &self.path {
            Some(path) => path.clone(),
            None => lumen_common::proc::login_env::var_os("PATH").unwrap_or_default(),
        };
        std::env::split_paths(&raw).collect()
    }

    /// Resolve a helper program on the configured PATH.
    pub fn which(&self, name: &str) -> Option<PathBuf> {
        for dir in self.search_dirs() {
            let direct = dir.join(name);
            if direct.is_file() && lumen_common::host::allows(&direct) {
                return Some(direct);
            }
            if cfg!(windows) {
                for suffix in ["exe", "cmd", "bat"] {
                    let candidate = dir.join(format!("{name}.{suffix}"));
                    if candidate.is_file() && lumen_common::host::allows(&candidate) {
                        return Some(candidate);
                    }
                }
            }
        }
        None
    }

    fn program(&self, name: &str) -> Result<PathBuf, String> {
        self.which(name)
            .ok_or_else(|| format!("{} helper not found on PATH: {name}", self.os.label()))
    }

    fn run(
        &self,
        program: &Path,
        args: &[String],
        env: &[(&str, String)],
    ) -> Result<RunOutput, String> {
        let name = program
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or("helper");
        let mut command = lumen_common::proc::command(program);
        command.args(args);
        for (key, value) in env {
            command.env(key, value);
        }
        let output = run_bounded(&mut command, self.timeout, || self.stopped())
            .map_err(|err| format!("{name}: {err}"))?;
        let Finished {
            status,
            stdout,
            stderr,
        } = output;
        if !status.success() {
            let detail = if stderr.trim().is_empty() {
                stdout.trim().to_owned()
            } else {
                stderr.trim().to_owned()
            };
            return Err(format!("{name} exited with {status}: {detail}"));
        }
        Ok(RunOutput { stdout })
    }

    /// Detect helpers and permission onboarding state.
    pub fn check_permissions(&self) -> PermissionReport {
        let names: &[&'static str] = match self.os {
            TargetOs::MacOs => &["screencapture", "osascript", "sips", "lsappinfo", "open"],
            TargetOs::Linux => &[],
            TargetOs::Windows => &["powershell", "pwsh"],
        };
        let helpers = names
            .iter()
            .map(|name| HelperStatus {
                name,
                found: self.which(name).is_some(),
            })
            .collect();
        let accessibility = if self.os == TargetOs::MacOs {
            self.which("osascript").and_then(|osascript| {
                let args = vec!["-e".to_owned(), OSA_ACCESSIBILITY.to_owned()];
                self.run(&osascript, &args, &[])
                    .ok()
                    .map(|out| out.stdout.trim().eq_ignore_ascii_case("true"))
            })
        } else {
            None
        };
        PermissionReport {
            os: self.os,
            helpers,
            accessibility,
            steps: permission_steps(self.os),
        }
    }

    /// Open the macOS Privacy pane for one onboarding step (`accessibility` or `screen_recording`).
    pub fn open_permission_settings(&self, step_id: &str) -> Result<(), String> {
        let Some(step) = permission_steps(self.os)
            .into_iter()
            .find(|step| step.id == step_id)
        else {
            return Err(format!("unknown permission step: {step_id}"));
        };
        let Some(link) = step.deep_link else {
            return Err(format!("{} has no settings deep link", self.os.label()));
        };
        let open = self.program("open")?;
        let args = vec![link];
        self.run(&open, &args, &[]).map(|_| ())
    }

    /// Run one action, refusing blocked shortcuts and (when configured) a tripped kill switch.
    pub fn execute(&self, action: &ComputerAction) -> Result<ComputerOutput, String> {
        if let Some(reason) = self.stopped() {
            return Err(reason);
        }
        if let ComputerAction::Key { chord } = action
            && let Some(effect) = blocked_shortcut(self.os, chord)
        {
            return Err(format!("refused shortcut {}: {effect}", chord.canonical()));
        }
        if let ComputerAction::Screenshot { region, display } = action {
            return self.screenshot(region.as_ref(), *display);
        }
        if let ComputerAction::Activate { app } = action {
            return self.activate(app);
        }
        if self.os == TargetOs::MacOs {
            self.ensure_target_front()?;
            return self.mac_input(action);
        }
        self.guard_target()?;
        self.desktop_input(action)
    }

    // ---- macOS (in-process Quartz events) ----

    // ---- Linux and Windows (in process) ----
}

fn unreachable_action() -> Result<ComputerOutput, String> {
    Err("action is not handled by this backend".to_owned())
}

fn done(text: String, used: Vec<&str>) -> ComputerOutput {
    ComputerOutput {
        text,
        image: None,
        mime: "",
        width: None,
        height: None,
        mapping: Mapping::default(),
        used: used.into_iter().map(str::to_owned).collect(),
    }
}
