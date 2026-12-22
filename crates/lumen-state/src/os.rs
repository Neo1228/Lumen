//! Desktop/OS helpers (notifications, opening URLs, program lookup).

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::State;
use crate::status::StatusMessage;

impl State {
    /// Put `text` on the clipboard and report it in the status line as "Copied `what`".
    pub fn copy_text(&mut self, text: &str, what: &str) {
        self.status = StatusMessage::from(if self.clipboard_set(text) {
            crate::i18n::tr_args(
                "state.msg.copied_what",
                &[(
                    "what",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&what)),
                )],
            )
        } else {
            crate::i18n::tr("state.msg.clipboard_unavailable")
        });
    }
}

/// Name of the primary shortcut modifier in user-facing text: `Cmd` on macOS, `Ctrl` elsewhere.
pub(crate) fn mod_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    }
}

/// Shift marker in user-facing key hints: `⇧` on macOS, `Shift+` elsewhere.
pub fn shift_prefix() -> &'static str {
    if cfg!(target_os = "macos") {
        "\u{21e7}"
    } else {
        "Shift+"
    }
}

pub(super) fn notify_desktop(title: &str, body: &str) {
    let _ = crate::notify::deliver_desktop(title, body, None);
}

/// The sound file to play: the user's own file when one is set and exists, else the system sound.
pub(super) fn notification_sound_path(
    sound: crate::settings::NotifySound,
    custom: &str,
) -> Option<String> {
    let custom = custom.trim();
    if !custom.is_empty() && std::path::Path::new(custom).is_file() {
        return Some(custom.to_owned());
    }
    let stem = sound.file_stem()?;
    cfg!(target_os = "macos").then(|| format!("/System/Library/Sounds/{stem}.aiff"))
}

/// Play `path` at `volume` percent and wait for it to finish. Only macOS has a player
/// (`afplay`); other systems have no built-in sound.
pub(super) fn play_sound_blocking(path: &str, volume: u8) {
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("afplay")
            .arg("-v")
            .arg(format!("{:.2}", f32::from(volume.min(100)) / 100.0))
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (path, volume);
}

/// Play a notification sound on a background thread.
pub(super) fn play_system_sound(sound: crate::settings::NotifySound, volume: u8, custom: &str) {
    let Some(path) = notification_sound_path(sound, custom) else {
        return;
    };
    std::thread::spawn(move || play_sound_blocking(&path, volume));
}

/// How often the OS settings are re-read while the window is focused. A change made in System
/// Settings shows up when the window regains focus, or within this interval.
const OS_PROBE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60);

/// The window has focus (the OS probe sleeps while it has not).
static WINDOW_FOCUSED: AtomicBool = AtomicBool::new(true);
/// The probe thread, to wake it when the window gains focus.
static OS_PROBE: std::sync::OnceLock<std::thread::Thread> = std::sync::OnceLock::new();

/// Tell the OS probe about window focus: gaining it re-reads the settings at once, and an
/// unfocused window is never probed.
pub(crate) fn note_window_focus(focused: bool) {
    let was = WINDOW_FOCUSED.swap(focused, Ordering::Relaxed);
    if focused
        && !was
        && let Some(thread) = OS_PROBE.get()
    {
        thread.unpark();
    }
}

/// Read Reduce Motion, High Contrast and (while `follow` is set) light/dark on one worker thread:
/// at once, again whenever the window regains focus, and every [`OS_PROBE_INTERVAL`] while it is
/// focused. The thread ends once the state drops the flags. Tests skip it so they stay
/// deterministic and fast.
pub(crate) fn watch_os_settings(
    reduce_motion: &Arc<AtomicBool>,
    high_contrast: &Arc<AtomicBool>,
    dark: &Arc<AtomicBool>,
    follow: &Arc<AtomicBool>,
) {
    if cfg!(test) {
        return;
    }
    let weak = (
        Arc::downgrade(reduce_motion),
        Arc::downgrade(high_contrast),
        Arc::downgrade(dark),
        Arc::downgrade(follow),
    );
    let spawned = std::thread::Builder::new()
        .name("lumen-os-probe".to_owned())
        .spawn(move || {
            loop {
                if WINDOW_FOCUSED.load(Ordering::Relaxed) {
                    let (Some(motion), Some(contrast), Some(dark), Some(follow)) = (
                        weak.0.upgrade(),
                        weak.1.upgrade(),
                        weak.2.upgrade(),
                        weak.3.upgrade(),
                    ) else {
                        return;
                    };
                    if let Some(value) = read_reduce_motion() {
                        motion.store(value, Ordering::Relaxed);
                    }
                    if let Some(value) = read_high_contrast() {
                        contrast.store(value, Ordering::Relaxed);
                    }
                    if follow.load(Ordering::Relaxed)
                        && let Some(value) = read_os_dark()
                    {
                        dark.store(value, Ordering::Relaxed);
                    }
                } else if weak.0.strong_count() == 0 {
                    return;
                }
                std::thread::park_timeout(OS_PROBE_INTERVAL);
            }
        });
    if let Ok(handle) = spawned {
        let _ = OS_PROBE.set(handle.thread().clone());
    }
}

/// Read the OS light/dark appearance once (`None`: unknown or unsupported).
pub(crate) fn read_os_dark() -> Option<bool> {
    #[cfg(target_os = "macos")]
    {
        // Light mode makes `defaults` fail with no output; dark prints `Dark`.
        let mut command = Command::new("defaults");
        command.args(["read", "-g", "AppleInterfaceStyle"]);
        probe_output(command).map(|text| text.trim().eq_ignore_ascii_case("dark"))
    }
    #[cfg(target_os = "linux")]
    {
        let mut command = Command::new("gsettings");
        command.args(["get", "org.gnome.desktop.interface", "color-scheme"]);
        probe_output(command).map(|text| text.contains("dark"))
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        None
    }
}

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
fn probe_output(mut command: Command) -> Option<String> {
    command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `defaults` prints `1`/`0` or `true`/`false`; `gsettings` prints `true`/`false`.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) fn parse_bool_setting(text: &str) -> Option<bool> {
    let value = text.trim().trim_matches('\'').trim();
    if value.eq_ignore_ascii_case("true") || value == "1" || value.eq_ignore_ascii_case("yes") {
        Some(true)
    } else if value.eq_ignore_ascii_case("false")
        || value == "0"
        || value.eq_ignore_ascii_case("no")
    {
        Some(false)
    } else {
        None
    }
}

/// Value of `name` in `reg query` output (`    Name    REG_SZ    data`, data may be empty).
#[cfg(any(windows, test))]
pub(crate) fn parse_reg_value(output: &str, name: &str) -> Option<String> {
    for line in output.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else {
            continue;
        };
        let Some(kind) = parts.next() else {
            continue;
        };
        if !key.eq_ignore_ascii_case(name) || !kind.to_ascii_uppercase().starts_with("REG_") {
            continue;
        }
        return Some(parts.collect::<Vec<_>>().join(" "));
    }
    None
}

/// `MinAnimate` is `0` when Windows animations are off (Reduce Motion equivalent).
#[cfg(any(windows, test))]
pub(crate) fn parse_windows_min_animate(output: &str) -> Option<bool> {
    let value = parse_reg_value(output, "MinAnimate")?;
    match value.trim() {
        "0" => Some(true),
        "1" => Some(false),
        _ => None,
    }
}

/// High Contrast is on when bit 0 of the `Flags` value is set (`126` off, `127` on).
#[cfg(any(windows, test))]
pub(crate) fn parse_windows_high_contrast(output: &str) -> Option<bool> {
    let value = parse_reg_value(output, "Flags")?;
    let value = value.trim();
    if value.eq_ignore_ascii_case("true") {
        return Some(true);
    }
    if value.eq_ignore_ascii_case("false") {
        return Some(false);
    }
    value.parse::<u32>().ok().map(|flags| flags & 1 != 0)
}

#[cfg(target_os = "macos")]
fn read_reduce_motion() -> Option<bool> {
    let mut command = Command::new("defaults");
    command.args(["read", "com.apple.universalaccess", "reduceMotion"]);
    probe_output(command).and_then(|text| parse_bool_setting(&text))
}

#[cfg(target_os = "linux")]
fn read_reduce_motion() -> Option<bool> {
    let mut command = Command::new("gsettings");
    command.args(["get", "org.gnome.desktop.interface", "enable-animations"]);
    // GNOME has one animations switch: off means reduced motion.
    probe_output(command)
        .and_then(|text| parse_bool_setting(&text))
        .map(|animations| !animations)
}

#[cfg(windows)]
fn read_reduce_motion() -> Option<bool> {
    let mut command = Command::new("reg.exe");
    command.args([
        "query",
        r"HKCU\Control Panel\Desktop\WindowMetrics",
        "/v",
        "MinAnimate",
    ]);
    probe_output(command).and_then(|text| parse_windows_min_animate(&text))
}

#[cfg(target_os = "macos")]
fn read_high_contrast() -> Option<bool> {
    let mut command = Command::new("defaults");
    command.args(["read", "com.apple.universalaccess", "increaseContrast"]);
    probe_output(command).and_then(|text| parse_bool_setting(&text))
}

#[cfg(target_os = "linux")]
fn read_high_contrast() -> Option<bool> {
    let mut command = Command::new("gsettings");
    command.args(["get", "org.gnome.desktop.a11y.interface", "high-contrast"]);
    if let Some(value) = probe_output(command).and_then(|text| parse_bool_setting(&text)) {
        return Some(value);
    }
    // KDE / other desktops without GNOME's schema: honour an explicit high-contrast GTK theme.
    std::env::var("GTK_THEME").ok().map(|theme| {
        let theme = theme.to_ascii_lowercase();
        theme.contains("highcontrast") || theme.contains("high-contrast")
    })
}

#[cfg(windows)]
fn read_high_contrast() -> Option<bool> {
    let mut command = Command::new("reg.exe");
    command.args([
        "query",
        r"HKCU\Control Panel\Accessibility\HighContrast",
        "/v",
        "Flags",
    ]);
    probe_output(command).and_then(|text| parse_windows_high_contrast(&text))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn read_reduce_motion() -> Option<bool> {
    None
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn read_high_contrast() -> Option<bool> {
    None
}

/// True for an `http://` or `https://` URL with a host and no whitespace or control characters:
/// the only thing handed to the system opener (a `file:` or custom-scheme link could launch a program).
pub(super) fn is_web_url(url: &str) -> bool {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"));
    rest.is_some_and(|rest| {
        !rest.is_empty()
            && !rest.starts_with('/')
            && !url.chars().any(|ch| ch.is_whitespace() || ch.is_control())
    })
}

/// Windows hands the URL to `rundll32 url.dll,FileProtocolHandler`, never a shell. The remaining
/// characters are rejected as defense in depth: they are shell/cmd metacharacters that a link in a
/// terminal or chat message must never smuggle into a command line (`cmd /C start` split on `&`).
#[cfg(windows)]
pub(super) fn is_windows_safe_url(url: &str) -> bool {
    is_web_url(url)
        && !url
            .chars()
            .any(|ch| matches!(ch, '&' | '|' | '^' | '<' | '>' | '%' | '"'))
}

pub(super) fn open_in_browser(url: &str) -> bool {
    #[cfg(windows)]
    if !is_windows_safe_url(url) {
        return false;
    }
    #[cfg(not(windows))]
    if !is_web_url(url) {
        return false;
    }
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut c = Command::new("open");
        c.arg(url);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut c = Command::new("xdg-open");
        c.arg(url);
        c
    };
    #[cfg(windows)]
    let mut command = {
        // No shell: `cmd /C start` would split the URL at `&` and run the rest.
        let mut c = Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", url]);
        c
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    crate::crash::spawn_reaped(command).is_some()
}

pub(super) fn find_program(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os(lumen_core::env::PATH)?;
    for dir in std::env::split_paths(&path_var) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidate = dir.join(name);
        if let Ok(meta) = fs::metadata(&candidate)
            && meta.is_file()
        {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            for ext in ["exe", "cmd", "bat"] {
                let candidate = dir.join(format!("{name}.{ext}"));
                if let Ok(meta) = fs::metadata(&candidate)
                    && meta.is_file()
                {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::is_web_url;
    #[cfg(windows)]
    use super::is_windows_safe_url;

    #[test]
    fn only_plain_web_urls_reach_the_system_opener() {
        for ok in ["https://app.invalid", "http://localhost:3000/a?b=1&c=2"] {
            assert!(is_web_url(ok), "{ok}");
        }
        for bad in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "ms-msdt:/id x",
            "https://",
            "https:///x",
            "https://a.com && calc",
            "https://a.com\nx",
            "",
        ] {
            assert!(!is_web_url(bad), "{bad}");
        }
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn os_bool_setting_outputs_parse_on_nix_hosts() {
        for yes in ["true", "true\n", "'true'", "1", "YES"] {
            assert_eq!(super::parse_bool_setting(yes), Some(true), "{yes}");
        }
        for no in ["false", " false \n", "'false'", "0", "no"] {
            assert_eq!(super::parse_bool_setting(no), Some(false), "{no}");
        }
        assert_eq!(super::parse_bool_setting(""), None);
        assert_eq!(super::parse_bool_setting("maybe"), None);
    }

    #[test]
    fn windows_registry_outputs_parse_on_every_host() {
        let min_animate_off = "\r\nHKEY_CURRENT_USER\\Control Panel\\Desktop\\WindowMetrics\r\n    MinAnimate    REG_SZ    0\r\n\r\n";
        assert_eq!(
            super::parse_windows_min_animate(min_animate_off),
            Some(true)
        );
        let min_animate_on = "HKEY_CURRENT_USER\n    MinAnimate    REG_SZ    1\n";
        assert_eq!(
            super::parse_windows_min_animate(min_animate_on),
            Some(false)
        );

        let high_contrast_off = "    Flags    REG_SZ    126\n";
        assert_eq!(
            super::parse_windows_high_contrast(high_contrast_off),
            Some(false)
        );
        let high_contrast_on = "    Flags    REG_SZ    127\n";
        assert_eq!(
            super::parse_windows_high_contrast(high_contrast_on),
            Some(true)
        );
        assert_eq!(super::parse_windows_high_contrast(""), None);
    }

    #[cfg(windows)]
    #[test]
    fn windows_url_validation_rejects_cmd_metacharacters() {
        for bad in [
            "https://a.com/?a=1&b=2",
            "https://a.com/%20",
            "https://a.com/|calc",
            "https://a.com/^x",
            "https://a.com/<x>",
            "https://a.com/\"x",
            "file:///etc/passwd",
        ] {
            assert!(!is_windows_safe_url(bad), "{bad}");
        }
        assert!(is_windows_safe_url("https://app.invalid/a?b=1"));
        assert!(is_windows_safe_url("http://localhost:3000"));
    }
}
