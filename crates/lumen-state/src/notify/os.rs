//! Native notification backends, sound and local-time helpers.
//!
//! Every backend runs off the UI thread: the caller spawns a worker and this module only runs one
//! bounded child process (or none on an unsupported host). All child stdio is nulled so a failing
//! helper can never block the worker or leak output to the terminal.

use std::process::{Command, Stdio};

#[cfg(unix)]
use lumen_core::timeutil::now_secs;

/// Human name of the host platform for the status card.
pub(super) const fn platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(target_os = "windows") {
        "Windows"
    } else if cfg!(target_os = "linux") {
        "Linux"
    } else {
        "this system"
    }
}

/// Command the desktop backend calls, or the empty string when there is no backend.
pub(super) const fn backend() -> &'static str {
    if cfg!(target_os = "macos") {
        "osascript"
    } else if cfg!(target_os = "windows") {
        "PowerShell toast"
    } else if cfg!(all(unix, not(target_os = "macos"))) {
        "notify-send"
    } else {
        ""
    }
}

pub(super) const fn tool_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "osascript"
    } else if cfg!(target_os = "windows") {
        "powershell"
    } else if cfg!(all(unix, not(target_os = "macos"))) {
        "notify-send"
    } else {
        ""
    }
}

pub(super) const fn desktop_supported() -> bool {
    cfg!(any(
        target_os = "macos",
        target_os = "windows",
        all(unix, not(target_os = "macos"))
    ))
}

pub(super) const fn sound_supported() -> bool {
    cfg!(target_os = "macos")
}

pub(super) fn tool_available() -> bool {
    static AVAILABLE: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        let name = tool_name();
        !name.is_empty() && crate::os::find_program(name).is_some()
    });
    *AVAILABLE
}

pub(super) const fn permission_note() -> &'static str {
    if cfg!(target_os = "macos") {
        "Banners are sent through osascript. macOS may ask you to allow notifications the first time; review them in System Settings › Notifications."
    } else if cfg!(target_os = "windows") {
        "Toasts are sent through Windows Notification Center with PowerShell. Check Focus assist and Windows Settings › Notifications if banners stay hidden."
    } else if cfg!(all(unix, not(target_os = "macos"))) {
        "Banners are sent with notify-send to your desktop notification service. The panel or focus assist may hide them."
    } else {
        "No native notification backend is available on this system."
    }
}

/// Whether this host can show a dock or taskbar badge, with the reason when it cannot.
pub(super) fn badge_support() -> (bool, &'static str) {
    if cfg!(target_os = "macos") {
        (
            false,
            "macOS Dock badges need the AppKit dockTile API; osascript and lsappinfo cannot set them.",
        )
    } else if cfg!(target_os = "windows") {
        (
            false,
            "Windows taskbar badges need the shell overlay API; script toasts cannot set them.",
        )
    } else if cfg!(all(unix, not(target_os = "macos"))) {
        if badge_helper().is_some() {
            (
                true,
                "Linux launcher badges are sent to the Unity LauncherEntry D-Bus service when a compatible dock is running.",
            )
        } else {
            (
                false,
                "Linux panels expose no portable taskbar badge without gdbus or dbus-send; the unread count stays on the Inbox button.",
            )
        }
    } else {
        (
            false,
            "This system exposes no taskbar badge API; the unread count stays on the Inbox button.",
        )
    }
}

/// D-Bus helper available for the Linux launcher badge.
#[cfg(all(unix, not(target_os = "macos")))]
fn badge_helper() -> Option<&'static str> {
    if crate::os::find_program("gdbus").is_some() {
        Some("gdbus")
    } else if crate::os::find_program("dbus-send").is_some() {
        Some("dbus-send")
    } else {
        None
    }
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn badge_helper() -> Option<&'static str> {
    None
}

/// Set the Linux launcher badge count through the Unity LauncherEntry API (read by KDE, Dash to
/// Dock, Plank and other compatible panels). Returns false on hosts without a scriptable badge.
pub(super) fn set_badge(count: usize) -> bool {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let Some(helper) = badge_helper() else {
            return false;
        };
        let visible = if count > 0 { "true" } else { "false" };
        let status = if helper == "gdbus" {
            run(Command::new("gdbus").args([
                "call",
                "--session",
                "--dest",
                "com.canonical.Unity.LauncherEntry",
                "--object-path",
                "/com/canonical/Unity/LauncherEntry",
                "--method",
                "com.canonical.Unity.LauncherEntry.Update",
                "application://lumen.desktop",
                &format!("{{'count': <int64 {count}>, 'count-visible': <{visible}>}}"),
            ]))
        } else {
            run(Command::new("dbus-send").args([
                "--session",
                "--type=method_call",
                "--dest=com.canonical.Unity.LauncherEntry",
                "/com/canonical/Unity/LauncherEntry",
                "com.canonical.Unity.LauncherEntry.Update",
                "string:application://lumen.desktop",
                &format!(
                    "dict:string:variant:'count',int64:{count},'count-visible',boolean:{visible}"
                ),
            ]))
        };
        status.is_ok_and(|status| status.success())
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        let _ = count;
        false
    }
}

/// Send one desktop banner. Blocks until the helper exits; call only from a worker thread.
/// `sound` is the selected macOS system sound file stem when the banner should play one.
/// Returns false when no helper could show the banner.
pub(super) fn deliver_desktop(title: &str, body: &str, sound: Option<&str>) -> bool {
    let title = single_line(title);
    let body = single_line(body);
    #[cfg(target_os = "macos")]
    {
        let mut script = format!(
            "display notification {} with title {}",
            apple_script_string(&body),
            apple_script_string(&title)
        );
        if let Some(name) = sound.filter(|name| !name.is_empty()) {
            script.push_str(&format!(" sound name {}", apple_script_string(name)));
        }
        run(Command::new("osascript").args(["-e", &script])).is_ok_and(|status| status.success())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = sound;
        if !linux_notification_service_ready() {
            return false;
        }
        run(Command::new("notify-send").args([title.as_str(), body.as_str()]))
            .is_ok_and(|status| status.success())
    }
    #[cfg(windows)]
    {
        let _ = sound;
        let script = windows_toast_script(&title, &body);
        let mut command = Command::new("powershell");
        command.args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            script.as_str(),
        ]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            command.creation_flags(0x0800_0000);
        }
        run(&mut command).is_ok_and(|status| status.success())
    }
    #[cfg(not(any(target_os = "macos", windows, unix)))]
    {
        let _ = (title, body, sound);
        false
    }
}

/// Probe the Linux desktop notification service before trying to show a banner; a dead service
/// would otherwise block `notify-send` until its own timeout.
#[cfg(all(unix, not(target_os = "macos")))]
fn linux_notification_service_ready() -> bool {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(2);
    for program in ["gdbus", "dbus-send"] {
        if crate::os::find_program(program).is_none() {
            continue;
        }
        let mut command = if program == "gdbus" {
            let mut command = Command::new("gdbus");
            command.args([
                "call",
                "--session",
                "--dest",
                "org.freedesktop.Notifications",
                "--object-path",
                "/org/freedesktop/Notifications",
                "--method",
                "org.freedesktop.Notifications.GetCapabilities",
            ]);
            command
        } else {
            let mut command = Command::new("dbus-send");
            command.args([
                "--session",
                "--dest=org.freedesktop.Notifications",
                "--type=method_call",
                "--print-reply",
                "/org/freedesktop/Notifications",
                "org.freedesktop.Notifications.GetCapabilities",
            ]);
            command
        };
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let Ok(mut child) = command.spawn() else {
            continue;
        };
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    if status.success() {
                        return true;
                    }
                    break;
                }
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
            }
        }
    }
    // A host without gdbus/dbus-send may still have a working notify-send.
    crate::os::find_program("gdbus").is_none() && crate::os::find_program("dbus-send").is_none()
}

#[cfg(any(target_os = "macos", all(unix, not(target_os = "macos")), windows))]
fn run(command: &mut Command) -> std::io::Result<std::process::ExitStatus> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
}

/// One line, trimmed, with control characters folded to spaces so a payload cannot inject
/// newlines into a script or XML text node.
fn single_line(value: &str) -> String {
    value
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(target_os = "macos")]
fn apple_script_string(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(windows)]
fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(windows)]
fn windows_toast_script(title: &str, body: &str) -> String {
    let xml = format!(
        "<toast><visual><binding template=\"ToastText02\"><text id=\"1\">{}</text><text id=\"2\">{}</text></binding></visual></toast>",
        xml_escape(title),
        xml_escape(body)
    );
    format!(
        "$ErrorActionPreference='SilentlyContinue';[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]|Out-Null;[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime]|Out-Null;$xml=New-Object Windows.Data.Xml.Dom.XmlDocument;$xml.LoadXml('{xml}');$toast=New-Object Windows.UI.Notifications.ToastNotification $xml;[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Lumen').Show($toast)"
    )
}

/// Minutes east of UTC used for the quiet-hours schedule. Tests override the clock minutes
/// directly; the production path reads the system zone once (`/etc/localtime`, a TZif file).
pub(super) fn local_offset_minutes() -> i32 {
    static OFFSET: std::sync::LazyLock<i32> =
        std::sync::LazyLock::new(compute_local_offset_minutes);
    *OFFSET
}

fn compute_local_offset_minutes() -> i32 {
    #[cfg(unix)]
    {
        if let Ok(bytes) = std::fs::read("/etc/localtime")
            && let Some(minutes) = tzif_offset_minutes(&bytes, now_secs() as i64)
        {
            return minutes;
        }
    }
    if let Ok(raw) = std::env::var("TZ")
        && let Some(minutes) = parse_fixed_offset(&raw)
    {
        return minutes;
    }
    0
}

fn parse_fixed_offset(raw: &str) -> Option<i32> {
    let raw = raw.trim();
    let sign = match raw.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let digits: String = raw[1..].chars().filter(|ch| *ch != ':').collect();
    if digits.len() != 4 || !digits.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    let hours: i32 = digits[0..2].parse().ok()?;
    let minutes: i32 = digits[2..4].parse().ok()?;
    Some(sign * (hours * 60 + minutes))
}

#[cfg(unix)]
fn tzif_offset_minutes(data: &[u8], now: i64) -> Option<i32> {
    fn u32_at(data: &[u8], at: usize) -> Option<u32> {
        let bytes = data.get(at..at + 4)?;
        Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }
    fn i32_at(data: &[u8], at: usize) -> Option<i32> {
        u32_at(data, at).map(|value| value as i32)
    }
    fn i64_at(data: &[u8], at: usize) -> Option<i64> {
        let bytes = data.get(at..at + 8)?;
        Some(i64::from_be_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    }
    #[derive(Clone, Copy)]
    struct Counts {
        gmt: usize,
        std: usize,
        leap: usize,
        time: usize,
        kind: usize,
        chars: usize,
    }
    fn counts(data: &[u8], at: usize) -> Option<Counts> {
        Some(Counts {
            gmt: u32_at(data, at)? as usize,
            std: u32_at(data, at + 4)? as usize,
            leap: u32_at(data, at + 8)? as usize,
            time: u32_at(data, at + 12)? as usize,
            kind: u32_at(data, at + 16)? as usize,
            chars: u32_at(data, at + 20)? as usize,
        })
    }
    if data.len() < 44 || data.get(0..4)? != b"TZif" || !matches!(data[4], b'2' | b'3' | b'4') {
        return None;
    }
    let first = counts(data, 20)?;
    let first_body =
        44 + first.time * 5 + first.kind * 6 + first.chars + first.leap * 8 + first.std + first.gmt;
    let second_header = first_body;
    if data.get(second_header..second_header + 4)? != b"TZif" {
        return None;
    }
    let second = counts(data, second_header + 20)?;
    let times_at = second_header + 44;
    let indices_at = times_at + second.time.checked_mul(8)?;
    let types_at = indices_at + second.time;
    if second.kind == 0 {
        return None;
    }
    let offset_of = |type_index: usize| -> Option<i32> {
        if type_index >= second.kind {
            return None;
        }
        let minutes = i32_at(data, types_at + type_index * 6)? / 60;
        Some(minutes)
    };
    if second.time == 0 {
        return offset_of(0);
    }
    let mut transition = 0usize;
    for index in 0..second.time {
        let at = i64_at(data, times_at + index * 8)?;
        if at <= now {
            transition = index;
        } else {
            break;
        }
    }
    let first_time = i64_at(data, times_at)?;
    if now < first_time {
        return offset_of(0);
    }
    let type_index = usize::from(*data.get(indices_at + transition)?);
    offset_of(type_index)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn tzif_v2(transitions: &[(i64, u8)], offsets: &[i32]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"TZif2");
        out.extend_from_slice(&[0u8; 15]);
        // First 32-bit block: no transitions, one type, one abbreviation char.
        for value in [0u32, 0, 0, 0, 1, 1] {
            out.extend_from_slice(&value.to_be_bytes());
        }
        out.extend_from_slice(&[0u8; 6]);
        out.push(0);
        // Second header.
        out.extend_from_slice(b"TZif2");
        out.extend_from_slice(&[0u8; 15]);
        for value in [
            0u32,
            0,
            0,
            transitions.len() as u32,
            offsets.len() as u32,
            1,
        ] {
            out.extend_from_slice(&value.to_be_bytes());
        }
        for &(at, _) in transitions {
            out.extend_from_slice(&at.to_be_bytes());
        }
        for &(_, index) in transitions {
            out.push(index);
        }
        for &offset in offsets {
            out.extend_from_slice(&(offset * 60).to_be_bytes());
            out.push(0);
            out.push(0);
        }
        out.push(0);
        out
    }

    #[test]
    fn tzif_offset_follows_transitions() {
        let data = tzif_v2(&[(1_000, 1), (5_000, 0)], &[60, 120]);
        assert_eq!(tzif_offset_minutes(&data, 500), Some(60));
        assert_eq!(tzif_offset_minutes(&data, 2_000), Some(120));
        assert_eq!(tzif_offset_minutes(&data, 9_000), Some(60));
        assert_eq!(tzif_offset_minutes(b"not a zone", 0), None);
    }

    #[test]
    fn fixed_tz_offsets_parse() {
        assert_eq!(parse_fixed_offset("+09:00"), Some(540));
        assert_eq!(parse_fixed_offset("-0530"), Some(-330));
        assert_eq!(parse_fixed_offset("UTC"), None);
    }
}
