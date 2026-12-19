//! Helper-process backends for desktop screenshots and input.
//!
//! Every backend runs ordinary programs found on PATH (or a supplied PATH) with argv arrays:
//! nothing is passed through a shell. Screenshots go to a temporary PNG that is read back and
//! removed; input uses cliclick/osascript on macOS, xdotool/ydotool on Linux and PowerShell
//! SendKeys/SendInput on Windows.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::action::{
    Button, ComputerAction, KeyChord, Modifiers, Region, TargetOs, blocked_shortcut, sendkeys_chord,
};
use crate::policy::{
    CoordinateScale, PngSize, parse_bounds, permission_steps, png_size, screencapture_region,
};

/// Result of one computer-use action.
#[derive(Clone, Debug)]
pub struct ComputerOutput {
    /// One-line description for the agent tool result.
    pub text: String,
    /// PNG bytes for screenshot actions.
    pub png: Option<Vec<u8>>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Physical pixels per logical point reported for screenshots.
    pub scale: CoordinateScale,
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
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_png_path() -> PathBuf {
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("lumen-computer-{}-{seq}.png", std::process::id()))
}

fn coord(value: f64) -> String {
    format!("{}", value.round() as i64)
}

fn button_number(button: Button) -> u8 {
    match button {
        Button::Left => 1,
        Button::Middle => 2,
        Button::Right => 3,
    }
}

fn cliclick_button(button: Button) -> &'static str {
    match button {
        Button::Left => "c",
        Button::Right => "rc",
        Button::Middle => "mc",
    }
}

fn modifier_names(modifiers: Modifiers) -> [(&'static str, bool); 4] {
    [
        ("cmd", modifiers.meta),
        ("ctrl", modifiers.control),
        ("alt", modifiers.alt),
        ("shift", modifiers.shift),
    ]
}

const MAC_KEY_CODES: [(&str, u32); 24] = [
    ("return", 36),
    ("tab", 48),
    ("space", 49),
    ("delete", 51),
    ("escape", 53),
    ("home", 115),
    ("end", 119),
    ("pageup", 116),
    ("pagedown", 121),
    ("arrowleft", 123),
    ("arrowright", 124),
    ("arrowdown", 125),
    ("arrowup", 126),
    ("f1", 122),
    ("f2", 120),
    ("f3", 99),
    ("f4", 118),
    ("f5", 96),
    ("f6", 97),
    ("f7", 98),
    ("f8", 100),
    ("f9", 101),
    ("f11", 103),
    ("f12", 111),
];

fn mac_key_code(key: &str) -> Option<u32> {
    MAC_KEY_CODES
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, code)| *code)
}

fn xdotool_key(key: &str) -> &str {
    match key {
        "return" => "Return",
        "tab" => "Tab",
        "space" => "space",
        "delete" => "BackSpace",
        "escape" => "Escape",
        "home" => "Home",
        "end" => "End",
        "pageup" => "Prior",
        "pagedown" => "Next",
        "arrowup" => "Up",
        "arrowdown" => "Down",
        "arrowleft" => "Left",
        "arrowright" => "Right",
        other => other,
    }
}

/// macOS AppleScript for typing through System Events (text passed as argv).
const OSA_KEYSTROKE_ARGV: &str =
    "on run argv\n  tell application \"System Events\" to keystroke (item 1 of argv)\nend run";
const OSA_GLOBAL_BOUNDS: &str = "tell application \"Finder\" to get bounds of window of desktop";
const OSA_ACCESSIBILITY: &str = "tell application \"System Events\" to get UI elements enabled";

const PS_SCREENSHOT: &str = r#"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
$bmp.Save($env:LUMEN_COMPUTER_TARGET, [System.Drawing.Imaging.ImageFormat]::Png)
$g.Dispose()
$bmp.Dispose()
"#;

const PS_MOUSE: &str = r#"
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class LumenMouse {
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, uint d, UIntPtr e);
}
"@
$x = [int]$env:LUMEN_COMPUTER_X
$y = [int]$env:LUMEN_COMPUTER_Y
[LumenMouse]::SetCursorPos($x, $y) | Out-Null
$script:down = [uint32]$env:LUMEN_COMPUTER_DOWN
$script:up = [uint32]$env:LUMEN_COMPUTER_UP
$script:count = [int]$env:LUMEN_COMPUTER_COUNT
for ($i = 0; $i -lt $script:count; $i++) {
  if ($script:down -ne 0) { [LumenMouse]::mouse_event($script:down, 0, 0, 0, [UIntPtr]::Zero) }
  if ($script:up -ne 0) { [LumenMouse]::mouse_event($script:up, 0, 0, 0, [UIntPtr]::Zero) }
}
"#;

const PS_DRAG: &str = r#"
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class LumenDrag {
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, uint d, UIntPtr e);
}
"@
$script:x1 = [int]$env:LUMEN_COMPUTER_X
$script:y1 = [int]$env:LUMEN_COMPUTER_Y
$script:x2 = [int]$env:LUMEN_COMPUTER_X2
$script:y2 = [int]$env:LUMEN_COMPUTER_Y2
[LumenDrag]::SetCursorPos($script:x1, $script:y1) | Out-Null
[LumenDrag]::mouse_event([uint32]$env:LUMEN_COMPUTER_DOWN, 0, 0, 0, [UIntPtr]::Zero)
[LumenDrag]::SetCursorPos($script:x2, $script:y2) | Out-Null
[LumenDrag]::mouse_event([uint32]$env:LUMEN_COMPUTER_UP, 0, 0, 0, [UIntPtr]::Zero)
"#;

const PS_SCROLL: &str = r#"
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class LumenScroll {
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, int d, UIntPtr e);
}
"@
[LumenScroll]::SetCursorPos([int]$env:LUMEN_COMPUTER_X, [int]$env:LUMEN_COMPUTER_Y) | Out-Null
[LumenScroll]::mouse_event(0x0800, 0, 0, [int]$env:LUMEN_COMPUTER_DELTA, [UIntPtr]::Zero)
"#;

const PS_SENDKEYS: &str = r#"
Add-Type -AssemblyName System.Windows.Forms
[System.Windows.Forms.SendKeys]::SendWait($env:LUMEN_COMPUTER_TEXT)
"#;

fn windows_button_flags(button: Button) -> (u32, u32) {
    match button {
        Button::Left => (0x0002, 0x0004),
        Button::Right => (0x0008, 0x0010),
        Button::Middle => (0x0020, 0x0040),
    }
}

struct RunOutput {
    stdout: String,
}

impl Computer {
    pub fn new(os: TargetOs) -> Self {
        Self {
            os,
            path: None,
            kill_file: None,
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

    pub fn os(&self) -> TargetOs {
        self.os
    }

    fn search_dirs(&self) -> Vec<PathBuf> {
        let raw = match &self.path {
            Some(path) => path.clone(),
            None => std::env::var_os("PATH").unwrap_or_default(),
        };
        std::env::split_paths(&raw).collect()
    }

    /// Resolve a helper program on the configured PATH.
    pub fn which(&self, name: &str) -> Option<PathBuf> {
        for dir in self.search_dirs() {
            let direct = dir.join(name);
            if direct.is_file() {
                return Some(direct);
            }
            if cfg!(windows) {
                for suffix in ["exe", "cmd", "bat"] {
                    let candidate = dir.join(format!("{name}.{suffix}"));
                    if candidate.is_file() {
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
        let mut command = Command::new(program);
        command.args(args);
        for (key, value) in env {
            command.env(key, value);
        }
        let output = command
            .output()
            .map_err(|err| format!("failed to run {}: {err}", program.display()))?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        if !output.status.success() {
            let detail = if stderr.trim().is_empty() {
                stdout.trim().to_owned()
            } else {
                stderr.trim().to_owned()
            };
            return Err(format!(
                "{} exited with {}: {}",
                program
                    .file_name()
                    .and_then(OsStr::to_str)
                    .unwrap_or("helper"),
                output.status,
                detail
            ));
        }
        Ok(RunOutput { stdout })
    }

    /// Detect helpers and permission onboarding state.
    pub fn check_permissions(&self) -> PermissionReport {
        let names: &[&'static str] = match self.os {
            TargetOs::MacOs => &["screencapture", "osascript", "cliclick"],
            TargetOs::Linux => &["grim", "import", "xdotool", "ydotool"],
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
        if let Some(path) = &self.kill_file
            && path.exists()
        {
            return Err(
                "computer use is stopped by the kill switch; release it in Settings > Browser & computer use"
                    .to_owned(),
            );
        }
        if let ComputerAction::Key { chord } = action
            && let Some(effect) = blocked_shortcut(self.os, chord)
        {
            return Err(format!("refused shortcut {}: {effect}", chord.canonical()));
        }
        match action {
            ComputerAction::Screenshot { region } => self.screenshot(region.as_ref()),
            ComputerAction::MouseMove { x, y } => match self.os {
                TargetOs::MacOs => self.mac_move(*x, *y),
                TargetOs::Linux => self.linux_move(*x, *y),
                TargetOs::Windows => self.windows_mouse(*x, *y, Button::Left, 0),
            },
            ComputerAction::Click {
                x,
                y,
                button,
                count,
                modifiers,
            } => match self.os {
                TargetOs::MacOs => self.mac_click(*x, *y, *button, *count, *modifiers),
                TargetOs::Linux => self.linux_click(*x, *y, *button, *count, *modifiers),
                TargetOs::Windows => self.windows_mouse(*x, *y, *button, (*count).max(1)),
            },
            ComputerAction::Drag {
                from_x,
                from_y,
                to_x,
                to_y,
                button,
                modifiers,
            } => match self.os {
                TargetOs::MacOs => {
                    self.mac_drag(*from_x, *from_y, *to_x, *to_y, *button, *modifiers)
                }
                TargetOs::Linux => {
                    self.linux_drag(*from_x, *from_y, *to_x, *to_y, *button, *modifiers)
                }
                TargetOs::Windows => self.windows_drag(*from_x, *from_y, *to_x, *to_y, *button),
            },
            ComputerAction::Type { text } => match self.os {
                TargetOs::MacOs => self.mac_type(text),
                TargetOs::Linux => self.linux_type(text),
                TargetOs::Windows => self.windows_sendkeys(text),
            },
            ComputerAction::Key { chord } => match self.os {
                TargetOs::MacOs => self.mac_key(chord),
                TargetOs::Linux => self.linux_key(chord),
                TargetOs::Windows => {
                    sendkeys_chord(chord).and_then(|text| self.windows_sendkeys(&text))
                }
            },
            ComputerAction::Scroll {
                x,
                y,
                delta_x,
                delta_y,
            } => match self.os {
                TargetOs::MacOs => Err(
                    "scroll needs cliclick/osascript fallback; not available on macOS".to_owned(),
                ),
                TargetOs::Linux => self.linux_scroll(*x, *y, *delta_x, *delta_y),
                TargetOs::Windows => self.windows_scroll(*x, *y, *delta_x, *delta_y),
            },
        }
    }

    fn screenshot(&self, region: Option<&Region>) -> Result<ComputerOutput, String> {
        let path = temp_png_path();
        let path_text = path.to_string_lossy().into_owned();
        let mut args: Vec<String> = Vec::new();
        let mut used: Vec<String> = Vec::new();
        match self.os {
            TargetOs::MacOs => {
                let program = self.program("screencapture")?;
                args.push("-x".to_owned());
                if let Some(region) = region {
                    args.push("-R".to_owned());
                    args.push(screencapture_region(region));
                }
                args.push(path_text);
                self.run(&program, &args, &[])?;
                used.push("screencapture".to_owned());
            }
            TargetOs::Linux => {
                if let Some(program) = self.which("grim") {
                    if let Some(region) = region {
                        args.extend([
                            "-g".to_owned(),
                            format!(
                                "{},{} {}x{}",
                                region.x.round() as i64,
                                region.y.round() as i64,
                                region.width.max(1.0).round() as i64,
                                region.height.max(1.0).round() as i64
                            ),
                        ]);
                    }
                    args.push(path_text);
                    self.run(&program, &args, &[])?;
                    used.push("grim".to_owned());
                } else {
                    let program = self.program("import")?;
                    args.push("-window".to_owned());
                    args.push("root".to_owned());
                    args.push(path_text);
                    self.run(&program, &args, &[])?;
                    used.push("import".to_owned());
                }
            }
            TargetOs::Windows => {
                let program = self.windows_powershell()?;
                let args = vec![
                    "-NoProfile".to_owned(),
                    "-NonInteractive".to_owned(),
                    "-Command".to_owned(),
                    PS_SCREENSHOT.to_owned(),
                ];
                self.run(&program, &args, &[("LUMEN_COMPUTER_TARGET", path_text)])?;
                used.push("powershell".to_owned());
            }
        }
        let bytes = fs::read(&path).map_err(|err| format!("screenshot file missing: {err}"));
        let _ = fs::remove_file(&path);
        let bytes = bytes?;
        let PngSize { width, height } = png_size(&bytes)?;
        let scale = self.screenshot_scale(width, height, &mut used);
        Ok(ComputerOutput {
            text: format!(
                "screenshot {width}x{height} px (coordinates use logical points, scale {:.2})",
                scale.scale_x
            ),
            png: Some(bytes),
            width: Some(width),
            height: Some(height),
            scale,
            used,
        })
    }

    fn screenshot_scale(&self, width: u32, height: u32, used: &mut Vec<String>) -> CoordinateScale {
        let bounds = match self.os {
            TargetOs::MacOs => self.which("osascript").and_then(|program| {
                let args = vec!["-e".to_owned(), OSA_GLOBAL_BOUNDS.to_owned()];
                self.run(&program, &args, &[]).ok()
            }),
            TargetOs::Linux => self.which("xdotool").and_then(|program| {
                let args = vec!["getdisplaygeometry".to_owned()];
                self.run(&program, &args, &[]).ok()
            }),
            TargetOs::Windows => None,
        };
        let Some(output) = bounds else {
            return CoordinateScale::default();
        };
        let dims = match self.os {
            TargetOs::MacOs => parse_bounds(&output.stdout).map(|(_, _, w, h)| (w, h)),
            _ => {
                let mut parts = output
                    .stdout
                    .split_whitespace()
                    .filter_map(|p| p.parse::<f64>().ok());
                match (parts.next(), parts.next()) {
                    (Some(w), Some(h)) if w > 0.0 && h > 0.0 => Some((w, h)),
                    _ => None,
                }
            }
        };
        match dims {
            Some((logical_w, logical_h)) => {
                used.push(
                    if self.os == TargetOs::MacOs {
                        "osascript"
                    } else {
                        "xdotool"
                    }
                    .to_owned(),
                );
                CoordinateScale::from_sizes(width, height, logical_w, logical_h)
            }
            None => CoordinateScale::default(),
        }
    }

    // ---- macOS (cliclick when present, osascript System Events fallback) ----

    fn cliclick_args(modifiers: Modifiers, prefix: &mut Vec<String>, suffix: &mut Vec<String>) {
        for (name, on) in modifier_names(modifiers) {
            if on {
                let cliclick_mod = if name == "ctrl" { "ctrl" } else { name };
                prefix.push(format!("kd:{cliclick_mod}"));
                suffix.push(format!("ku:{cliclick_mod}"));
            }
        }
    }

    fn mac_move(&self, x: f64, y: f64) -> Result<ComputerOutput, String> {
        let Some(cliclick) = self.which("cliclick") else {
            return Err("moving the pointer on macOS needs cliclick on PATH (System Events cannot move the pointer)".to_owned());
        };
        let args = vec![format!("m:{},{}", coord(x), coord(y))];
        self.run(&cliclick, &args, &[])?;
        Ok(done(
            format!("moved pointer to {x:.0},{y:.0}"),
            vec!["cliclick"],
        ))
    }

    fn mac_click(
        &self,
        x: f64,
        y: f64,
        button: Button,
        count: u8,
        modifiers: Modifiers,
    ) -> Result<ComputerOutput, String> {
        let count = count.max(1);
        if let Some(cliclick) = self.which("cliclick") {
            let mut args = Vec::new();
            let mut suffix = Vec::new();
            Self::cliclick_args(modifiers, &mut args, &mut suffix);
            let base = cliclick_button(button);
            if count == 2 && button == Button::Left {
                args.push(format!("dc:{},{}", coord(x), coord(y)));
            } else {
                for _ in 0..count {
                    args.push(format!("{base}:{},{}", coord(x), coord(y)));
                }
            }
            args.extend(suffix);
            self.run(&cliclick, &args, &[])?;
            return Ok(done(format!("clicked {x:.0},{y:.0}"), vec!["cliclick"]));
        }
        if button != Button::Left || count > 1 || modifiers.any() {
            return Err(
                "this click needs cliclick on PATH; System Events supports only a plain left click"
                    .to_owned(),
            );
        }
        let osascript = self.program("osascript")?;
        let script = format!(
            "tell application \"System Events\" to click at {{{}, {}}}",
            coord(x),
            coord(y)
        );
        self.run(&osascript, &["-e".to_owned(), script], &[])?;
        Ok(done(format!("clicked {x:.0},{y:.0}"), vec!["osascript"]))
    }

    fn mac_drag(
        &self,
        from_x: f64,
        from_y: f64,
        to_x: f64,
        to_y: f64,
        _button: Button,
        modifiers: Modifiers,
    ) -> Result<ComputerOutput, String> {
        let Some(cliclick) = self.which("cliclick") else {
            return Err("dragging on macOS needs cliclick on PATH".to_owned());
        };
        let mut args = Vec::new();
        let mut suffix = Vec::new();
        Self::cliclick_args(modifiers, &mut args, &mut suffix);
        args.push(format!("dd:{},{}", coord(from_x), coord(from_y)));
        args.push(format!("dm:{},{}", coord(to_x), coord(to_y)));
        args.push(format!("du:{},{}", coord(to_x), coord(to_y)));
        args.extend(suffix);
        self.run(&cliclick, &args, &[])?;
        Ok(done(
            format!("dragged {from_x:.0},{from_y:.0} to {to_x:.0},{to_y:.0}"),
            vec!["cliclick"],
        ))
    }

    fn mac_type(&self, text: &str) -> Result<ComputerOutput, String> {
        if let Some(cliclick) = self.which("cliclick") {
            let args = vec![format!("t:{text}")];
            self.run(&cliclick, &args, &[])?;
            return Ok(done(
                format!("typed {} characters", text.chars().count()),
                vec!["cliclick"],
            ));
        }
        let osascript = self.program("osascript")?;
        let args = vec![
            "-e".to_owned(),
            OSA_KEYSTROKE_ARGV.to_owned(),
            text.to_owned(),
        ];
        self.run(&osascript, &args, &[])?;
        Ok(done(
            format!("typed {} characters", text.chars().count()),
            vec!["osascript"],
        ))
    }

    fn mac_key(&self, chord: &KeyChord) -> Result<ComputerOutput, String> {
        let osascript = self.program("osascript")?;
        let mut using: Vec<&'static str> = Vec::new();
        for (name, on) in modifier_names(chord.modifiers) {
            if on {
                using.push(match name {
                    "cmd" => "command down",
                    "ctrl" => "control down",
                    "alt" => "option down",
                    _ => "shift down",
                });
            }
        }
        let using_clause = if using.is_empty() {
            String::new()
        } else {
            format!(" using {{{}}}", using.join(", "))
        };
        let args = if let Some(code) = mac_key_code(&chord.key) {
            let script =
                format!("tell application \"System Events\" to key code {code}{using_clause}");
            vec!["-e".to_owned(), script]
        } else {
            let script = format!(
                "on run argv\n  tell application \"System Events\" to keystroke (item 1 of argv){using_clause}\nend run"
            );
            vec!["-e".to_owned(), script, chord.key.clone()]
        };
        self.run(&osascript, &args, &[])?;
        Ok(done(
            format!("pressed {}", chord.canonical()),
            vec!["osascript"],
        ))
    }

    // ---- Linux (xdotool, else ydotool) ----

    fn linux_move(&self, x: f64, y: f64) -> Result<ComputerOutput, String> {
        if let Some(xdotool) = self.which("xdotool") {
            let args = vec![
                "mousemove".to_owned(),
                "--sync".to_owned(),
                coord(x),
                coord(y),
            ];
            self.run(&xdotool, &args, &[])?;
            return Ok(done(
                format!("moved pointer to {x:.0},{y:.0}"),
                vec!["xdotool"],
            ));
        }
        if let Some(ydotool) = self.which("ydotool") {
            let args = vec![
                "mousemove".to_owned(),
                "--absolute".to_owned(),
                coord(x),
                coord(y),
            ];
            self.run(&ydotool, &args, &[])?;
            return Ok(done(
                format!("moved pointer to {x:.0},{y:.0}"),
                vec!["ydotool"],
            ));
        }
        Err("Linux input needs xdotool or ydotool on PATH".to_owned())
    }

    fn linux_click(
        &self,
        x: f64,
        y: f64,
        button: Button,
        count: u8,
        modifiers: Modifiers,
    ) -> Result<ComputerOutput, String> {
        let count = count.max(1);
        if let Some(xdotool) = self.which("xdotool") {
            let mut args: Vec<String> = Vec::new();
            let mut holds: Vec<&'static str> = Vec::new();
            if modifiers.control {
                holds.push("ctrl");
            }
            if modifiers.alt {
                holds.push("alt");
            }
            if modifiers.shift {
                holds.push("shift");
            }
            if modifiers.meta {
                holds.push("super");
            }
            for hold in &holds {
                args.push("keydown".to_owned());
                args.push((*hold).to_owned());
            }
            args.extend([
                "mousemove".to_owned(),
                "--sync".to_owned(),
                coord(x),
                coord(y),
                "click".to_owned(),
                "--repeat".to_owned(),
                count.to_string(),
                button_number(button).to_string(),
            ]);
            for hold in holds.iter().rev() {
                args.push("keyup".to_owned());
                args.push((*hold).to_owned());
            }
            self.run(&xdotool, &args, &[])?;
            return Ok(done(format!("clicked {x:.0},{y:.0}"), vec!["xdotool"]));
        }
        if let Some(ydotool) = self.which("ydotool") {
            let move_args = vec![
                "mousemove".to_owned(),
                "--absolute".to_owned(),
                coord(x),
                coord(y),
            ];
            self.run(&ydotool, &move_args, &[])?;
            let code = match button {
                Button::Left => "0x40",
                Button::Right => "0x41",
                Button::Middle => "0x42",
            };
            for _ in 0..count {
                let args = vec!["click".to_owned(), code.to_owned()];
                self.run(&ydotool, &args, &[])?;
            }
            return Ok(done(format!("clicked {x:.0},{y:.0}"), vec!["ydotool"]));
        }
        Err("Linux input needs xdotool or ydotool on PATH".to_owned())
    }

    fn linux_drag(
        &self,
        from_x: f64,
        from_y: f64,
        to_x: f64,
        to_y: f64,
        button: Button,
        _modifiers: Modifiers,
    ) -> Result<ComputerOutput, String> {
        if let Some(xdotool) = self.which("xdotool") {
            let b = button_number(button).to_string();
            let args = vec![
                "mousemove".to_owned(),
                "--sync".to_owned(),
                coord(from_x),
                coord(from_y),
                "mousedown".to_owned(),
                b.clone(),
                "mousemove".to_owned(),
                "--sync".to_owned(),
                coord(to_x),
                coord(to_y),
                "mouseup".to_owned(),
                b,
            ];
            self.run(&xdotool, &args, &[])?;
            return Ok(done(
                format!("dragged {from_x:.0},{from_y:.0} to {to_x:.0},{to_y:.0}"),
                vec!["xdotool"],
            ));
        }
        if let Some(ydotool) = self.which("ydotool") {
            let code = match button {
                Button::Left => "0x40",
                Button::Right => "0x41",
                Button::Middle => "0x42",
            };
            let before = vec![
                "mousemove".to_owned(),
                "--absolute".to_owned(),
                coord(from_x),
                coord(from_y),
            ];
            self.run(&ydotool, &before, &[])?;
            let down = vec!["mousedown".to_owned(), code.to_owned()];
            self.run(&ydotool, &down, &[])?;
            let to = vec![
                "mousemove".to_owned(),
                "--absolute".to_owned(),
                coord(to_x),
                coord(to_y),
            ];
            self.run(&ydotool, &to, &[])?;
            let up = vec!["mouseup".to_owned(), code.to_owned()];
            self.run(&ydotool, &up, &[])?;
            return Ok(done(
                format!("dragged {from_x:.0},{from_y:.0} to {to_x:.0},{to_y:.0}"),
                vec!["ydotool"],
            ));
        }
        Err("Linux input needs xdotool or ydotool on PATH".to_owned())
    }

    fn linux_type(&self, text: &str) -> Result<ComputerOutput, String> {
        if let Some(xdotool) = self.which("xdotool") {
            let args = vec![
                "type".to_owned(),
                "--delay".to_owned(),
                "1".to_owned(),
                "--".to_owned(),
                text.to_owned(),
            ];
            self.run(&xdotool, &args, &[])?;
            return Ok(done(
                format!("typed {} characters", text.chars().count()),
                vec!["xdotool"],
            ));
        }
        if let Some(ydotool) = self.which("ydotool") {
            let args = vec!["type".to_owned(), text.to_owned()];
            self.run(&ydotool, &args, &[])?;
            return Ok(done(
                format!("typed {} characters", text.chars().count()),
                vec!["ydotool"],
            ));
        }
        Err("Linux input needs xdotool or ydotool on PATH".to_owned())
    }

    fn linux_key(&self, chord: &KeyChord) -> Result<ComputerOutput, String> {
        let Some(xdotool) = self.which("xdotool") else {
            return Err(
                "key chords on Linux need xdotool; ydotool requires numeric key codes".to_owned(),
            );
        };
        let mut combo: Vec<String> = Vec::new();
        if chord.modifiers.control {
            combo.push("ctrl".to_owned());
        }
        if chord.modifiers.alt {
            combo.push("alt".to_owned());
        }
        if chord.modifiers.shift {
            combo.push("shift".to_owned());
        }
        if chord.modifiers.meta {
            combo.push("super".to_owned());
        }
        combo.push(xdotool_key(&chord.key).to_owned());
        let args = vec![
            "key".to_owned(),
            "--clearmodifiers".to_owned(),
            combo.join("+"),
        ];
        self.run(&xdotool, &args, &[])?;
        Ok(done(
            format!("pressed {}", chord.canonical()),
            vec!["xdotool"],
        ))
    }

    fn linux_scroll(
        &self,
        x: f64,
        y: f64,
        delta_x: i32,
        delta_y: i32,
    ) -> Result<ComputerOutput, String> {
        let Some(xdotool) = self.which("xdotool") else {
            return Err("scrolling on Linux needs xdotool".to_owned());
        };
        let cap = |delta: i32| delta.clamp(-20, 20).unsigned_abs().to_string();
        let mut args = vec![
            "mousemove".to_owned(),
            "--sync".to_owned(),
            coord(x),
            coord(y),
        ];
        if delta_y != 0 {
            let button = if delta_y > 0 { "5" } else { "4" };
            args.extend([
                "click".to_owned(),
                "--repeat".to_owned(),
                cap(delta_y),
                button.to_owned(),
            ]);
        }
        if delta_x != 0 {
            let button = if delta_x > 0 { "7" } else { "6" };
            args.extend([
                "click".to_owned(),
                "--repeat".to_owned(),
                cap(delta_x),
                button.to_owned(),
            ]);
        }
        self.run(&xdotool, &args, &[])?;
        Ok(done(format!("scrolled at {x:.0},{y:.0}"), vec!["xdotool"]))
    }

    // ---- Windows (PowerShell SendKeys / SendInput) ----

    fn windows_powershell(&self) -> Result<PathBuf, String> {
        self.which("powershell")
            .or_else(|| self.which("pwsh"))
            .ok_or_else(|| "Windows computer use needs PowerShell on PATH".to_owned())
    }

    fn run_ps(&self, script: &str, env: &[(&str, String)]) -> Result<ComputerOutput, String> {
        let program = self.windows_powershell()?;
        let args = vec![
            "-NoProfile".to_owned(),
            "-NonInteractive".to_owned(),
            "-Command".to_owned(),
            script.to_owned(),
        ];
        self.run(&program, &args, env)?;
        Ok(done(
            "powershell action complete".to_owned(),
            vec!["powershell"],
        ))
    }

    fn windows_mouse(
        &self,
        x: f64,
        y: f64,
        button: Button,
        count: u8,
    ) -> Result<ComputerOutput, String> {
        let (down, up) = if count == 0 {
            (0u32, 0u32)
        } else {
            windows_button_flags(button)
        };
        let mut out = self.run_ps(
            PS_MOUSE,
            &[
                ("LUMEN_COMPUTER_X", coord(x)),
                ("LUMEN_COMPUTER_Y", coord(y)),
                ("LUMEN_COMPUTER_DOWN", down.to_string()),
                ("LUMEN_COMPUTER_UP", up.to_string()),
                ("LUMEN_COMPUTER_COUNT", count.max(1).to_string()),
            ],
        )?;
        out.text = if count == 0 {
            format!("moved pointer to {x:.0},{y:.0}")
        } else {
            format!("clicked {x:.0},{y:.0}")
        };
        Ok(out)
    }

    fn windows_drag(
        &self,
        from_x: f64,
        from_y: f64,
        to_x: f64,
        to_y: f64,
        button: Button,
    ) -> Result<ComputerOutput, String> {
        let (down, up) = windows_button_flags(button);
        let mut out = self.run_ps(
            PS_DRAG,
            &[
                ("LUMEN_COMPUTER_X", coord(from_x)),
                ("LUMEN_COMPUTER_Y", coord(from_y)),
                ("LUMEN_COMPUTER_X2", coord(to_x)),
                ("LUMEN_COMPUTER_Y2", coord(to_y)),
                ("LUMEN_COMPUTER_DOWN", down.to_string()),
                ("LUMEN_COMPUTER_UP", up.to_string()),
            ],
        )?;
        out.text = format!("dragged {from_x:.0},{from_y:.0} to {to_x:.0},{to_y:.0}");
        Ok(out)
    }

    fn windows_scroll(
        &self,
        x: f64,
        y: f64,
        delta_x: i32,
        delta_y: i32,
    ) -> Result<ComputerOutput, String> {
        let wheel = (-delta_y.clamp(-20, 20)) * 120;
        let mut args = vec![
            ("LUMEN_COMPUTER_X", coord(x)),
            ("LUMEN_COMPUTER_Y", coord(y)),
            ("LUMEN_COMPUTER_DELTA", wheel.to_string()),
        ];
        if delta_x != 0 {
            args.push((
                "LUMEN_COMPUTER_DELTA_H",
                (delta_x.clamp(-20, 20) * 120).to_string(),
            ));
        }
        let mut out = self.run_ps(PS_SCROLL, &args)?;
        out.text = format!("scrolled at {x:.0},{y:.0}");
        Ok(out)
    }

    fn windows_sendkeys(&self, text: &str) -> Result<ComputerOutput, String> {
        let mut out = self.run_ps(PS_SENDKEYS, &[("LUMEN_COMPUTER_TEXT", text.to_owned())])?;
        out.text = format!("sent {} characters", text.chars().count());
        Ok(out)
    }
}

fn done(text: String, used: Vec<&str>) -> ComputerOutput {
    ComputerOutput {
        text,
        png: None,
        width: None,
        height: None,
        scale: CoordinateScale::default(),
        used: used.into_iter().map(str::to_owned).collect(),
    }
}
