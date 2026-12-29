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

    /// The frontmost application.
    fn front_app(&self) -> Result<FrontApp, String> {
        match self.os {
            TargetOs::MacOs => {
                let lsappinfo = self.program("lsappinfo")?;
                let front = self.run(&lsappinfo, &["front".to_owned()], &[])?;
                let asn = front.stdout.trim().to_owned();
                let info = self.run(&lsappinfo, &["info".to_owned(), asn], &[])?;
                Ok(FrontApp::parse(&info.stdout))
            }
            TargetOs::Linux | TargetOs::Windows => self
                .focused_app()
                .map(|name| FrontApp::named(&name))
                .ok_or_else(|| "this desktop does not report the focused window".to_owned()),
        }
    }

    #[cfg(any(target_os = "linux", windows))]
    fn focused_app(&self) -> Option<String> {
        self.path
            .is_none()
            .then(crate::desktop::focused_app)
            .flatten()
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    fn focused_app(&self) -> Option<String> {
        None
    }

    #[cfg(target_os = "linux")]
    fn request_x11_front(&self, app: &str) -> Result<(), String> {
        if self.path.is_some() {
            return Err("window focus is disabled with a custom helper PATH".to_owned());
        }
        crate::x11::activate(app)
    }

    #[cfg(not(target_os = "linux"))]
    fn request_x11_front(&self, _app: &str) -> Result<(), String> {
        Err("X11 window focus is only available on Linux".to_owned())
    }

    /// Ask the system to bring `app` forward; the caller checks that it happened.
    fn request_front(&self, app: &str) -> Result<(), String> {
        match self.os {
            TargetOs::MacOs => {
                let bundle_id = app.contains('.') && !app.contains(' ') && !app.ends_with(".app");
                let flag = if bundle_id { "-b" } else { "-a" };
                let open = self.program("open")?;
                self.run(&open, &[flag.to_owned(), app.to_owned()], &[])
                    .map(|_| ())
            }
            TargetOs::Linux => self.request_x11_front(app),
            TargetOs::Windows => {
                let program = self.windows_powershell()?;
                let args =
                    ["-NoProfile", "-NonInteractive", "-Command", PS_ACTIVATE].map(str::to_owned);
                self.run(&program, &args, &[("LUMEN_COMPUTER_APP", app.to_owned())])
                    .map(|_| ())
            }
        }
    }

    fn windows_powershell(&self) -> Result<PathBuf, String> {
        self.which("powershell")
            .or_else(|| self.which("pwsh"))
            .ok_or_else(|| "Windows computer use needs PowerShell on PATH".to_owned())
    }

    fn activate(&self, app: &str) -> Result<ComputerOutput, String> {
        let app = app.trim();
        if app.is_empty() || app.starts_with('-') {
            return Err("computer_activate needs an application name or bundle id".to_owned());
        }
        // Native Wayland windows cannot be raised from outside; one that has focus needs no request.
        if self.front_app().is_ok_and(|front| front.is(app)) {
            return Ok(done(format!("{app} is frontmost"), Vec::new()));
        }
        self.request_front(app)?;
        let deadline = Instant::now() + ACTIVATE_WAIT.min(self.timeout);
        loop {
            let front = self.front_app()?;
            if front.is(app) {
                return Ok(done(format!("{app} is frontmost"), Vec::new()));
            }
            if let Some(reason) = self.stopped() {
                return Err(reason);
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "{app} did not come to the front ({} is frontmost)",
                    front.name
                ));
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// Refuse input unless the chosen application is frontmost, bringing it forward first
    /// (approving an action leaves Lumen in front).
    fn ensure_target_front(&self) -> Result<(), String> {
        let Some(app) = &self.target else {
            return Err(
                "no target application: call computer_activate with the app name before sending input"
                    .to_owned(),
            );
        };
        if self.front_app()?.is(app) {
            return Ok(());
        }
        self.activate(app).map(|_| ())
    }

    fn screenshot(
        &self,
        region: Option<&Region>,
        display: Option<u32>,
    ) -> Result<ComputerOutput, String> {
        let path = temp_image_path("png");
        let mut used: Vec<String> = Vec::new();
        let displays = self.displays();
        // A further display is captured as its own rectangle of the global space.
        let whole = match (region, display.unwrap_or(1)) {
            (Some(_), _) | (None, 1) => None,
            (None, number) => {
                let found = usize::try_from(number)
                    .ok()
                    .and_then(|number| number.checked_sub(1))
                    .and_then(|index| displays.get(index));
                let Some(&(x, y, width, height)) = found else {
                    return Err(format!(
                        "no display {number}; this machine reports {}",
                        displays.len().max(1)
                    ));
                };
                Some(Region {
                    x,
                    y,
                    width,
                    height,
                })
            }
        };
        let area = region.or(whole.as_ref());
        let shot = match self.grab_in_process(area, whole.is_some()) {
            Some(shot) => shot?,
            None => {
                if self.os != TargetOs::MacOs {
                    return Err("screen capture is disabled with a custom helper PATH".to_owned());
                }
                let shot = self
                    .capture(area, &path, &mut used)
                    .and_then(|()| {
                        fs::read(&path).map_err(|err| format!("screenshot file missing: {err}"))
                    })
                    .and_then(|bytes| self.encode(area, whole.is_some(), &path, bytes, &mut used));
                // Absent when the capture itself failed.
                let _ = fs::remove_file(&path);
                shot?
            }
        };
        let mut note = String::new();
        if displays.len() > 1 {
            note = format!("; {} displays, pick one with `display`", displays.len());
        }
        if let Ok(front) = self.front_app() {
            note.push_str(&format!("; frontmost app: {}", front.name));
        }
        Ok(ComputerOutput {
            text: format!(
                "screenshot {}x{} px; give computer_* coordinates as pixels of this image{note}",
                shot.width, shot.height
            ),
            image: Some(shot.bytes),
            mime: shot.mime,
            width: Some(shot.width),
            height: Some(shot.height),
            mapping: shot.mapping,
            used,
        })
    }

    /// Capture, scale and encode without spawning anything. `None` means use the helpers.
    #[cfg(target_os = "macos")]
    fn grab_in_process(
        &self,
        area: Option<&Region>,
        whole_display: bool,
    ) -> Option<Result<Shot, String>> {
        if self.os != TargetOs::MacOs || self.path.is_some() {
            return None;
        }
        let rect = area.map(|r| (r.x, r.y, r.width, r.height));
        let image = crate::mac::grab(rect)?;
        let width = u32::try_from(image.width()).ok()?;
        let height = u32::try_from(image.height()).ok()?;
        let (origin_x, origin_y, span_w, span_h) = match rect {
            Some(rect) => rect,
            None => {
                let &(_, _, w, h) = self.displays().first()?;
                (0.0, 0.0, w, h)
            }
        };
        let wanted = if area.is_some() && !whole_display {
            width.max(height)
        } else {
            span_w.max(span_h).round() as u32
        };
        let (out_w, out_h) = shot_size(width, height, wanted);
        Some(
            crate::mac::encode_png(&image, out_w, out_h).map(|bytes| Shot {
                bytes,
                mime: "image/png",
                width: out_w,
                height: out_h,
                mapping: Mapping {
                    origin_x,
                    origin_y,
                    scale_x: span_w / f64::from(out_w),
                    scale_y: span_h / f64::from(out_h),
                },
            }),
        )
    }

    #[cfg(any(target_os = "linux", windows))]
    fn grab_in_process(
        &self,
        area: Option<&Region>,
        whole_display: bool,
    ) -> Option<Result<Shot, String>> {
        if self.path.is_some() || self.os == TargetOs::MacOs {
            return None;
        }
        let rect = area.map(|r| (r.x, r.y, r.width, r.height));
        Some(crate::desktop::capture(rect).and_then(|(image, covered)| {
            let (width, height) = image.dimensions();
            let (origin_x, origin_y, span_w, span_h) = covered;
            // A full screen is shrunk to logical size; a zoomed region keeps its detail.
            let wanted = if area.is_some() && !whole_display {
                width.max(height)
            } else {
                span_w.max(span_h).round() as u32
            };
            let (out_w, out_h) = shot_size(width, height, wanted);
            let rgb = crate::desktop::scaled_rgb(&image, out_w, out_h);
            Ok(Shot {
                bytes: encode_png(&rgb, out_w, out_h)?,
                mime: "image/png",
                width: out_w,
                height: out_h,
                mapping: Mapping {
                    origin_x,
                    origin_y,
                    scale_x: span_w / f64::from(out_w),
                    scale_y: span_h / f64::from(out_h),
                },
            })
        }))
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    fn grab_in_process(
        &self,
        _area: Option<&Region>,
        _whole_display: bool,
    ) -> Option<Result<Shot, String>> {
        None
    }

    /// Display rectangles known to the system, main display first. Empty when unknown.
    fn displays(&self) -> Vec<(f64, f64, f64, f64)> {
        if self.path.is_some() {
            return Vec::new();
        }
        #[cfg(target_os = "macos")]
        if self.os == TargetOs::MacOs {
            return crate::mac::displays();
        }
        #[cfg(any(target_os = "linux", windows))]
        if self.os != TargetOs::MacOs {
            return crate::desktop::displays();
        }
        Vec::new()
    }

    /// Shrink and compress a capture, and say how its pixels map back to the screen.
    fn encode(
        &self,
        region: Option<&Region>,
        whole_display: bool,
        path: &Path,
        png: Vec<u8>,
        used: &mut Vec<String>,
    ) -> Result<Shot, String> {
        let PngSize { width, height } = png_size(&png)?;
        // Screen units covered by the capture.
        let (origin_x, origin_y, span_w, span_h) = match region {
            Some(region) => (region.x, region.y, region.width, region.height),
            None => {
                let (w, h) = self
                    .logical_desktop(used)
                    .unwrap_or((f64::from(width), f64::from(height)));
                (0.0, 0.0, w, h)
            }
        };
        let shot = |bytes, mime, width: u32, height: u32| Shot {
            bytes,
            mime,
            width,
            height,
            mapping: Mapping {
                origin_x,
                origin_y,
                scale_x: span_w / f64::from(width),
                scale_y: span_h / f64::from(height),
            },
        };
        let Some(sips) = self.which("sips") else {
            return Ok(shot(png, "image/png", width, height));
        };
        // A full screen is shrunk to logical size; a zoomed region keeps its Retina detail.
        let wanted = match region {
            Some(_) if !whole_display => width.max(height),
            _ => span_w.max(span_h).round() as u32,
        };
        let (out_w, out_h) = shot_size(width, height, wanted);
        let jpeg_path = temp_image_path("jpg");
        let mut jpeg = Vec::new();
        for quality in [70, 45] {
            let args = [
                "-s",
                "format",
                "jpeg",
                "-s",
                "formatOptions",
                &quality.to_string(),
                "-z",
                &out_h.to_string(),
                &out_w.to_string(),
                &path.to_string_lossy(),
                "--out",
                &jpeg_path.to_string_lossy(),
            ]
            .map(str::to_owned);
            let encoded = self.run(&sips, &args, &[]).and_then(|_| {
                fs::read(&jpeg_path).map_err(|err| format!("encoded screenshot missing: {err}"))
            });
            // Absent when the encoder failed.
            let _ = fs::remove_file(&jpeg_path);
            jpeg = encoded?;
            if jpeg.len() <= SHOT_BYTE_BUDGET {
                break;
            }
        }
        used.push("sips".to_owned());
        Ok(shot(jpeg, "image/jpeg", out_w, out_h))
    }

    fn capture(
        &self,
        region: Option<&Region>,
        path: &Path,
        used: &mut Vec<String>,
    ) -> Result<(), String> {
        let program = self.program("screencapture")?;
        let mut args = vec!["-x".to_owned()];
        if let Some(region) = region {
            args.push("-R".to_owned());
            args.push(screencapture_region(region));
        }
        args.push(path.to_string_lossy().into_owned());
        self.run(&program, &args, &[])?;
        used.push("screencapture".to_owned());
        Ok(())
    }

    /// Size of the desktop in points, which the captured pixels may exceed.
    fn logical_desktop(&self, used: &mut Vec<String>) -> Option<(f64, f64)> {
        if let Some(&(_, _, width, height)) = self.displays().first() {
            return Some((width, height));
        }
        let program = self.which("osascript")?;
        let args = ["-e".to_owned(), OSA_GLOBAL_BOUNDS.to_owned()];
        let output = self.run(&program, &args, &[]).ok()?;
        used.push("osascript".to_owned());
        parse_bounds(&output.stdout).map(|(_, _, w, h)| (w, h))
    }

    // ---- macOS (in-process Quartz events) ----

    #[cfg(target_os = "macos")]
    fn mac_input(&self, action: &ComputerAction) -> Result<ComputerOutput, String> {
        use crate::mac;

        // A custom helper PATH means a test or a sandbox: never post to the real desktop.
        if self.path.is_some() {
            return Err("native input is disabled with a custom helper PATH".to_owned());
        }
        let text = match action {
            ComputerAction::MouseMove { x, y } => {
                mac::move_to(*x, *y)?;
                format!("moved pointer to {x:.0},{y:.0}")
            }
            ComputerAction::Click {
                x,
                y,
                button,
                count,
                modifiers,
            } => {
                mac::click(*x, *y, *button, *count, *modifiers)?;
                format!("clicked {x:.0},{y:.0}")
            }
            ComputerAction::Drag {
                from_x,
                from_y,
                to_x,
                to_y,
                button,
                modifiers,
            } => {
                let (from, to) = ((*from_x, *from_y), (*to_x, *to_y));
                mac::drag(from, to, *button, *modifiers, || self.stopped())?;
                format!("dragged {from_x:.0},{from_y:.0} to {to_x:.0},{to_y:.0}")
            }
            ComputerAction::Type { text } => {
                mac::type_text(None, text, |piece| {
                    if let Some(reason) = self.stopped() {
                        return Err(reason);
                    }
                    // Focus can move while a long text is typed.
                    if piece > 0 && piece % 5 == 0 {
                        self.ensure_target_front()?;
                    }
                    Ok(())
                })?;
                format!("typed {} characters", text.chars().count())
            }
            ComputerAction::Key { chord } => {
                if chord.key.chars().count() == 1 && !self.qwerty_layout() {
                    self.mac_layout_key(chord)?;
                } else {
                    mac::press(None, chord)?;
                }
                format!("pressed {}", chord.canonical())
            }
            ComputerAction::Scroll {
                x,
                y,
                delta_x,
                delta_y,
            } => {
                mac::scroll(*x, *y, *delta_x, *delta_y)?;
                format!("scrolled at {x:.0},{y:.0}")
            }
            ComputerAction::Screenshot { .. } | ComputerAction::Activate { .. } => {
                return unreachable_action();
            }
        };
        Ok(done(text, Vec::new()))
    }

    /// Whether key codes mean the letters printed on a US keyboard.
    #[cfg(target_os = "macos")]
    fn qwerty_layout(&self) -> bool {
        let Some(defaults) = self.which("defaults") else {
            return true;
        };
        let args = [
            "read",
            "com.apple.HIToolbox",
            "AppleCurrentKeyboardLayoutInputSourceID",
        ]
        .map(str::to_owned);
        self.run(&defaults, &args, &[])
            .map_or(true, |out| is_qwerty(out.stdout.trim()))
    }

    /// Let System Events translate a character through the current layout.
    #[cfg(target_os = "macos")]
    fn mac_layout_key(&self, chord: &KeyChord) -> Result<(), String> {
        let using: Vec<&str> = [
            (chord.modifiers.meta, "command down"),
            (chord.modifiers.control, "control down"),
            (chord.modifiers.alt, "option down"),
            (chord.modifiers.shift, "shift down"),
        ]
        .into_iter()
        .filter_map(|(on, name)| on.then_some(name))
        .collect();
        let using = if using.is_empty() {
            String::new()
        } else {
            format!(" using {{{}}}", using.join(", "))
        };
        let script = format!(
            "on run argv\n  tell application \"System Events\" to keystroke (item 1 of argv){using}\nend run"
        );
        let osascript = self.program("osascript")?;
        let args = ["-e".to_owned(), script, chord.key.clone()];
        self.run(&osascript, &args, &[]).map(|_| ())
    }

    #[cfg(not(target_os = "macos"))]
    fn mac_input(&self, _action: &ComputerAction) -> Result<ComputerOutput, String> {
        if self.path.is_some() {
            return Err("native input is disabled with a custom helper PATH".to_owned());
        }
        Err("macOS input is only available on macOS".to_owned())
    }

    // ---- Linux and Windows (in process) ----

    #[cfg(any(target_os = "linux", windows))]
    fn desktop_input(&self, action: &ComputerAction) -> Result<ComputerOutput, String> {
        use crate::desktop;

        // A custom helper PATH means a test or a sandbox: never post to the real desktop.
        if self.path.is_some() {
            return Err("native input is disabled with a custom helper PATH".to_owned());
        }
        let text = match action {
            ComputerAction::MouseMove { x, y } => {
                desktop::move_to(*x, *y)?;
                format!("moved pointer to {x:.0},{y:.0}")
            }
            ComputerAction::Click {
                x,
                y,
                button,
                count,
                modifiers,
            } => {
                desktop::click(*x, *y, *button, *count, *modifiers)?;
                format!("clicked {x:.0},{y:.0}")
            }
            ComputerAction::Drag {
                from_x,
                from_y,
                to_x,
                to_y,
                button,
                modifiers,
            } => {
                desktop::drag((*from_x, *from_y), (*to_x, *to_y), *button, *modifiers)?;
                format!("dragged {from_x:.0},{from_y:.0} to {to_x:.0},{to_y:.0}")
            }
            ComputerAction::Type { text } => {
                desktop::type_text(text, || {
                    if let Some(reason) = self.stopped() {
                        return Err(reason);
                    }
                    self.guard_target()
                })?;
                format!("typed {} characters", text.chars().count())
            }
            ComputerAction::Key { chord } => {
                desktop::press(chord)?;
                format!("pressed {}", chord.canonical())
            }
            ComputerAction::Scroll {
                x,
                y,
                delta_x,
                delta_y,
            } => {
                desktop::scroll(*x, *y, *delta_x, *delta_y)?;
                format!("scrolled at {x:.0},{y:.0}")
            }
            ComputerAction::Screenshot { .. } | ComputerAction::Activate { .. } => {
                return unreachable_action();
            }
        };
        Ok(done(text, Vec::new()))
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    fn desktop_input(&self, _action: &ComputerAction) -> Result<ComputerOutput, String> {
        Err(format!(
            "{} input is only available on {}",
            self.os.label(),
            self.os.label()
        ))
    }

    /// Require the target application in front, except where the desktop cannot say which
    /// window has focus (most Wayland compositors).
    fn guard_target(&self) -> Result<(), String> {
        let wayland = self.os == TargetOs::Linux
            && self.path.is_none()
            && lumen_common::proc::login_env::var_os("WAYLAND_DISPLAY").is_some();
        if wayland && self.front_app().is_err() {
            return Ok(());
        }
        self.ensure_target_front()
    }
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
