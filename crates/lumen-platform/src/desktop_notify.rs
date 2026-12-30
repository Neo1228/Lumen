//! Native notification backends, launcher badge and banner delivery.
//!
//! Every backend runs off the UI thread: the caller spawns a worker and this module only runs one
//! bounded child process (or none on an unsupported host). All child stdio is nulled so a failing
//! helper can never block the worker or leak output to the terminal.

use std::process::{Command, Stdio};

/// Human name of the host platform for the status card.
pub const fn platform() -> &'static str {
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
pub const fn backend() -> &'static str {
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

pub const fn tool_name() -> &'static str {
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

pub const fn desktop_supported() -> bool {
    cfg!(any(
        target_os = "macos",
        target_os = "windows",
        all(unix, not(target_os = "macos"))
    ))
}

pub fn sound_supported() -> bool {
    static AVAILABLE: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        crate::os_ui::sound_players(lumen_i18n::DesktopOs::current())
            .iter()
            .any(|name| crate::process::find_program(name).is_some())
    });
    *AVAILABLE
}

pub fn tool_available() -> bool {
    static AVAILABLE: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        let name = tool_name();
        !name.is_empty() && crate::process::find_program(name).is_some()
    });
    *AVAILABLE
}

pub const fn permission_note() -> &'static str {
    if cfg!(target_os = "macos") {
        "Banners are posted by Lumen Notifier, so clicking one returns to Lumen. macOS may ask you to allow them the first time; review them in System Settings › Notifications."
    } else if cfg!(target_os = "windows") {
        "Toasts are sent through Windows Notification Center with PowerShell. Check Focus assist and Windows Settings › Notifications if banners stay hidden."
    } else if cfg!(all(unix, not(target_os = "macos"))) {
        "Banners are sent with notify-send to your desktop notification service. The panel or focus assist may hide them."
    } else {
        "No native notification backend is available on this system."
    }
}

/// Whether this host can show a dock or taskbar badge, with the reason when it cannot.
pub fn badge_support() -> (bool, &'static str) {
    if cfg!(target_os = "macos") {
        (true, "The count is shown on the Lumen Dock icon.")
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
    if crate::process::find_program("gdbus").is_some() {
        Some("gdbus")
    } else if crate::process::find_program("dbus-send").is_some() {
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
pub fn set_badge(count: usize) -> bool {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let Some(helper) = badge_helper() else {
            return false;
        };
        let visible = if count > 0 { "true" } else { "false" };
        let status = if helper == "gdbus" {
            run(
                lumen_common::proc::command(lumen_common::host::program("gdbus")).args([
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
                ]),
            )
        } else {
            run(lumen_common::proc::command(lumen_common::host::program("dbus-send")).args([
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
pub fn deliver_desktop(title: &str, body: &str, sound: Option<&str>) -> bool {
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
        run(
            lumen_common::proc::command(lumen_common::host::program("osascript"))
                .args(["-e", &script]),
        )
        .is_ok_and(|status| status.success())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = sound;
        if !linux_notification_service_ready() {
            return false;
        }
        run(
            lumen_common::proc::command(lumen_common::host::program("notify-send"))
                .args([title.as_str(), body.as_str()]),
        )
        .is_ok_and(|status| status.success())
    }
    #[cfg(windows)]
    {
        let _ = sound;
        let script = crate::os_ui::windows_toast_script(&title, &body);
        let mut command = lumen_common::proc::powershell(&script);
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
        if crate::process::find_program(program).is_none() {
            continue;
        }
        let mut command = if program == "gdbus" {
            let mut command = lumen_common::proc::command(lumen_common::host::program("gdbus"));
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
            let mut command = lumen_common::proc::command(lumen_common::host::program("dbus-send"));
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
    crate::process::find_program("gdbus").is_none()
        && crate::process::find_program("dbus-send").is_none()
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
pub fn single_line(value: &str) -> String {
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
