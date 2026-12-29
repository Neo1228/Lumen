//! What differs by desktop OS in labels and system helpers. Every function takes the platform as
//! an argument, so each variant is tested on any build host.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::settings::NotifySound;

/// A desktop operating system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopOs {
    Mac,
    Windows,
    Linux,
}

impl DesktopOs {
    /// The system this process runs on; other unixes behave like Linux.
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Mac
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

/// Rewrite Mac key names (`⌘⇧N`, `Cmd+K`) into the ones printed on `os`'s keyboards.
#[must_use]
pub fn localize_keys(text: &str, os: DesktopOs) -> Cow<'_, str> {
    let glyph = |ch: char| matches!(ch, '⌘' | '⇧' | '⌥' | '⌃');
    if os == DesktopOs::Mac {
        return if text.contains("Cmd/Ctrl") {
            Cow::Owned(text.replace("Cmd/Ctrl", "Cmd"))
        } else {
            Cow::Borrowed(text)
        };
    }
    if !text.contains("Cmd") && !text.contains(glyph) {
        return Cow::Borrowed(text);
    }
    let text = text
        .replace("Cmd/Ctrl", "Ctrl")
        .replace("Cmd+", "Ctrl+")
        .replace("Cmd-", "Ctrl-");
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if !glyph(ch) {
            out.push(ch);
            continue;
        }
        let mut run = vec![ch];
        while let Some(next) = chars.next_if(|next| glyph(*next)) {
            run.push(next);
        }
        let mut names = Vec::new();
        for (marks, name) in [
            (&['⌘', '⌃'][..], "Ctrl"),
            (&['⌥'][..], "Alt"),
            (&['⇧'][..], "Shift"),
        ] {
            if run.iter().any(|mark| marks.contains(mark)) {
                names.push(name);
            }
        }
        out.push_str(&names.join("+"));
        let mut rest = chars.clone();
        let joins = match (rest.next(), rest.next()) {
            (None, _) => false,
            (Some('-'), Some(after)) => !after.is_alphabetic(),
            (Some(next), _) => !next.is_whitespace() && !matches!(next, '+' | ')' | ','),
        };
        if joins {
            out.push('+');
        }
    }
    Cow::Owned(out)
}

/// The system settings page for one permission `pane`, or `None` when `os` has no such page.
#[must_use]
pub fn settings_page(os: DesktopOs, pane: &str) -> Option<&'static str> {
    match (os, pane) {
        (DesktopOs::Mac, "notifications") => {
            Some("x-apple.systempreferences:com.apple.Notifications-Settings.extension")
        }
        (DesktopOs::Mac, "microphone") => {
            Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")
        }
        (DesktopOs::Mac, "camera") => {
            Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Camera")
        }
        (DesktopOs::Mac, "screen") => {
            Some("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
        }
        (DesktopOs::Mac, "fulldisk") => {
            Some("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")
        }
        (DesktopOs::Mac, "localnetwork") => {
            Some("x-apple.systempreferences:com.apple.preference.security?Privacy_LocalNetwork")
        }
        (DesktopOs::Mac, "accessibility") => {
            Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        }
        (DesktopOs::Mac, "automation") => {
            Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Automation")
        }
        (DesktopOs::Mac, "bluetooth") => {
            Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Bluetooth")
        }
        (DesktopOs::Windows, "notifications") => Some("ms-settings:notifications"),
        (DesktopOs::Windows, "microphone") => Some("ms-settings:privacy-microphone"),
        (DesktopOs::Windows, "camera") => Some("ms-settings:privacy-webcam"),
        _ => None,
    }
}

/// Open a [`settings_page`] address. Tests never launch anything.
pub(crate) fn open_settings_page(url: &'static str) -> bool {
    if cfg!(test) {
        return true;
    }
    let mut command = lumen_common::proc::command(lumen_common::host::program(if cfg!(windows) {
        "explorer.exe"
    } else {
        "open"
    }));
    command
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    crate::crash::spawn_reaped(command).is_some()
}

/// A hidden, non-interactive PowerShell running `script`. Pass data through the environment so
/// it is never parsed as script.
pub(crate) fn powershell(script: &str) -> Command {
    let mut command = lumen_common::proc::command(lumen_common::host::program("powershell"));
    command.args(["-NoProfile", "-NonInteractive", "-STA", "-Command", script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(0x0800_0000);
    }
    command
}

/// The file for a notification sound: the user's own when it exists, else a system one.
pub(crate) fn sound_file(os: DesktopOs, sound: NotifySound, custom: &str) -> Option<String> {
    let custom = custom.trim();
    if !custom.is_empty() && Path::new(custom).is_file() {
        return Some(custom.to_owned());
    }
    let stem = sound.file_stem()?;
    Some(match os {
        DesktopOs::Mac => format!("/System/Library/Sounds/{stem}.aiff"),
        DesktopOs::Linux => {
            let name = match sound {
                NotifySound::Ping | NotifySound::Pop => "message-new-instant",
                NotifySound::Tink | NotifySound::Morse => "bell",
                NotifySound::Basso | NotifySound::Sosumi => "dialog-error",
                NotifySound::Funk | NotifySound::Blow => "dialog-warning",
                NotifySound::Hero => "complete",
                _ => "message",
            };
            format!("/usr/share/sounds/freedesktop/stereo/{name}.oga")
        }
        DesktopOs::Windows => {
            let name = match sound {
                NotifySound::Ping | NotifySound::Pop => "Windows Notify System Generic",
                NotifySound::Tink | NotifySound::Morse => "ding",
                NotifySound::Basso | NotifySound::Sosumi => "chord",
                NotifySound::Hero => "tada",
                NotifySound::Funk | NotifySound::Blow => "chimes",
                _ => "notify",
            };
            format!(r"C:\Windows\Media\{name}.wav")
        }
    })
}

/// The players this module knows for `os`, best first.
pub(crate) const fn sound_players(os: DesktopOs) -> &'static [&'static str] {
    match os {
        DesktopOs::Mac => &["afplay"],
        DesktopOs::Linux => &["paplay", "pw-play", "canberra-gtk-play"],
        DesktopOs::Windows => &["powershell"],
    }
}

/// Whether the player on `os` can change the volume (Windows' `SoundPlayer` cannot).
#[must_use]
pub const fn sound_volume_supported(os: DesktopOs) -> bool {
    !matches!(os, DesktopOs::Windows)
}

/// The command that plays `path` to its end at `volume` percent.
pub(crate) fn sound_command(
    os: DesktopOs,
    path: &str,
    volume: u8,
    has: impl Fn(&str) -> bool,
) -> Option<Command> {
    let player = *sound_players(os).iter().find(|player| has(player))?;
    let volume = volume.min(100);
    let level = f32::from(volume) / 100.0;
    let mut command = lumen_common::proc::command(lumen_common::host::program(player));
    match player {
        "afplay" => {
            command.arg("-v").arg(format!("{level:.2}")).arg(path);
        }
        "paplay" => {
            command
                .arg(format!("--volume={}", u32::from(volume) * 65_536 / 100))
                .arg(path);
        }
        "pw-play" => {
            command.arg(format!("--volume={level:.2}")).arg(path);
        }
        "canberra-gtk-play" => {
            command.arg("-f").arg(path);
        }
        _ => {
            if volume == 0 {
                return None;
            }
            command = powershell("(New-Object Media.SoundPlayer $env:LUMEN_SOUND).PlaySync()");
            command.env("LUMEN_SOUND", path);
        }
    }
    Some(command)
}

/// A toast for the Windows notification center. The sender id is registered first: Windows drops
/// toasts from an unknown one without an error.
#[cfg(any(windows, test))]
pub(crate) fn windows_toast_script(title: &str, body: &str) -> String {
    let escape = |value: &str| {
        value
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            // `'` would end the PowerShell literal, as would the typographic quotes.
            .replace('\'', "&apos;")
            .replace('\u{2018}', "&#8216;")
            .replace('\u{2019}', "&#8217;")
            .replace('\u{201a}', "&#8218;")
            .replace('\u{201b}', "&#8219;")
    };
    let xml = format!(
        "<toast><visual><binding template=\"ToastText02\"><text id=\"1\">{}</text><text id=\"2\">{}</text></binding></visual></toast>",
        escape(title),
        escape(body)
    );
    format!(
        "$ErrorActionPreference='Stop';$k='HKCU:\\Software\\Classes\\AppUserModelId\\Lumen';if(-not(Test-Path $k)){{New-Item $k -Force|Out-Null;New-ItemProperty $k -Name DisplayName -Value 'Lumen'|Out-Null}};[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]|Out-Null;[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime]|Out-Null;$xml=New-Object Windows.Data.Xml.Dom.XmlDocument;$xml.LoadXml('{xml}');$toast=New-Object Windows.UI.Notifications.ToastNotification $xml;[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Lumen').Show($toast)"
    )
}

/// The native folder dialog for `os`, or `None` when no program that shows one is installed.
pub(crate) fn folder_chooser_for(os: DesktopOs, has: impl Fn(&str) -> bool) -> Option<Command> {
    chooser_for(os, has, Chooser::Folder)
}

/// The native file dialog for `os`, or `None` when no program that shows one is installed.
pub(crate) fn file_chooser_for(os: DesktopOs, has: impl Fn(&str) -> bool) -> Option<Command> {
    chooser_for(os, has, Chooser::File)
}

/// The native dialog that picks several files, printing one path per line.
pub(crate) fn files_chooser_for(os: DesktopOs, has: impl Fn(&str) -> bool) -> Option<Command> {
    chooser_for(os, has, Chooser::Files)
}

#[derive(Clone, Copy)]
enum Chooser {
    Folder,
    File,
    Files,
}

fn chooser_for(os: DesktopOs, has: impl Fn(&str) -> bool, pick: Chooser) -> Option<Command> {
    let folder = matches!(pick, Chooser::Folder);
    let several = matches!(pick, Chooser::Files);
    match os {
        DesktopOs::Mac => {
            let mut command = lumen_common::proc::command(lumen_common::host::program("osascript"));
            let lines: &[&str] = match pick {
                Chooser::Folder => &["POSIX path of (choose folder)"],
                Chooser::File => &["POSIX path of (choose file)"],
                Chooser::Files => &[
                    "set picked to choose file with multiple selections allowed",
                    "set out to \"\"",
                    "repeat with item_ in picked",
                    "set out to out & POSIX path of item_ & linefeed",
                    "end repeat",
                    "return out",
                ],
            };
            for line in lines {
                command.args(["-e", line]);
            }
            Some(command)
        }
        DesktopOs::Windows => has("powershell").then(|| {
            let (dialog, chosen) = if folder {
                ("FolderBrowserDialog", "SelectedPath")
            } else {
                ("OpenFileDialog", "FileName")
            };
            let (setup, print) = if several {
                (
                    "$d.Multiselect=$true;",
                    "$d.FileNames|ForEach-Object{[Console]::Out.WriteLine($_)}".to_owned(),
                )
            } else {
                ("", format!("[Console]::Out.WriteLine($d.{chosen})"))
            };
            powershell(&format!(
                "Add-Type -AssemblyName System.Windows.Forms;[Console]::OutputEncoding=[Text.Encoding]::UTF8;$d=New-Object System.Windows.Forms.{dialog};{setup}if($d.ShowDialog() -eq 'OK'){{{print}}}"
            ))
        }),
        DesktopOs::Linux => {
            if has("zenity") {
                let mut command = lumen_common::proc::command(lumen_common::host::program("zenity"));
                command.arg("--file-selection");
                if folder {
                    command.arg("--directory");
                }
                if several {
                    command.args(["--multiple", "--separator=\n"]);
                }
                Some(command)
            } else if has("kdialog") {
                let mut command = lumen_common::proc::command(lumen_common::host::program("kdialog"));
                command.arg(if folder {
                    "--getexistingdirectory"
                } else {
                    "--getopenfilename"
                });
                if several {
                    command.args(["--multiple", "--separate-output"]);
                }
                Some(command)
            } else {
                None
            }
        }
    }
}

/// Stands for the Windows Recycle Bin where a trash folder path is expected.
pub(crate) fn recycle_bin() -> PathBuf {
    PathBuf::from("::recycle-bin")
}

/// Send `path` to the Windows Recycle Bin.
pub(crate) fn recycle_command(path: &Path) -> Command {
    let mut command = powershell(
        "$ErrorActionPreference='Stop';Add-Type -AssemblyName Microsoft.VisualBasic;$p=$env:LUMEN_PATH;if([IO.Directory]::Exists($p)){[Microsoft.VisualBasic.FileIO.FileSystem]::DeleteDirectory($p,'OnlyErrorDialogs','SendToRecycleBin')}else{[Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($p,'OnlyErrorDialogs','SendToRecycleBin')}",
    );
    command.env("LUMEN_PATH", path);
    command
}

/// Message ids of the privacy card (title, subtitle, recheck description).
#[must_use]
pub const fn privacy_card_ids(os: DesktopOs) -> (&'static str, &'static str, &'static str) {
    match os {
        DesktopOs::Mac => (
            "settings_a.privacy.permissions_title",
            "settings_a.privacy.permissions_subtitle",
            "settings_a.privacy.refresh_desc",
        ),
        DesktopOs::Windows | DesktopOs::Linux => (
            "platform.settings.permissions_title",
            "platform.settings.permissions_subtitle",
            "platform.settings.permissions_refresh_desc",
        ),
    }
}

/// Label of the unread badge switch.
#[must_use]
pub const fn unread_badge_id(os: DesktopOs) -> &'static str {
    match os {
        DesktopOs::Mac => "settings_a.notify.dock_unread",
        DesktopOs::Windows | DesktopOs::Linux => "platform.notify.launcher_unread",
    }
}

/// Placeholder of the machine-name field.
#[must_use]
pub const fn machine_name_hint_id(os: DesktopOs) -> &'static str {
    match os {
        DesktopOs::Mac => "settings.my_mac",
        DesktopOs::Windows | DesktopOs::Linux => "platform.settings.my_computer",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(command: &Command) -> Vec<String> {
        command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn mac_key_names_become_ctrl_names_elsewhere() {
        for os in [DesktopOs::Windows, DesktopOs::Linux] {
            for (from, to) in [
                ("⌘F", "Ctrl+F"),
                ("⌘⇧N", "Ctrl+Shift+N"),
                ("Ctrl+⇧N", "Ctrl+Shift+N"),
                ("⌘⌥T", "Ctrl+Alt+T"),
                ("⌘= / ⌘- now", "Ctrl+= / Ctrl+- now"),
                ("Use ⌘⇧-click", "Use Ctrl+Shift-click"),
                ("Press Cmd+/ to open", "Press Ctrl+/ to open"),
                ("Cmd/Ctrl+K", "Ctrl+K"),
                ("⌘Enter steers", "Ctrl+Enter steers"),
                ("plain text", "plain text"),
            ] {
                assert_eq!(localize_keys(from, os), to, "{from}");
            }
        }
        assert_eq!(localize_keys("⌘⇧N Cmd+K", DesktopOs::Mac), "⌘⇧N Cmd+K");
    }

    #[test]
    fn settings_pages_exist_only_where_the_system_has_them() {
        assert!(settings_page(DesktopOs::Mac, "fulldisk").is_some());
        assert_eq!(
            settings_page(DesktopOs::Windows, "microphone"),
            Some("ms-settings:privacy-microphone")
        );
        assert_eq!(settings_page(DesktopOs::Windows, "fulldisk"), None);
        for pane in ["notifications", "microphone", "camera", "screen"] {
            assert_eq!(settings_page(DesktopOs::Linux, pane), None);
        }
    }

    #[test]
    fn every_system_has_a_sound_command_when_a_player_is_installed() {
        for os in [DesktopOs::Mac, DesktopOs::Windows, DesktopOs::Linux] {
            let path = sound_file(os, NotifySound::Glass, "").unwrap_or_default();
            assert!(!path.is_empty(), "{os:?}");
            assert!(sound_command(os, &path, 50, |_| true).is_some(), "{os:?}");
            assert!(sound_command(os, &path, 50, |_| false).is_none(), "{os:?}");
            assert_eq!(sound_file(os, NotifySound::None, ""), None);
        }
        let pw = sound_command(DesktopOs::Linux, "a.oga", 50, |name| name == "pw-play");
        assert_eq!(
            pw.map(|c| args(&c)),
            Some(vec!["--volume=0.50".into(), "a.oga".into()])
        );
        assert!(!sound_volume_supported(DesktopOs::Windows));
    }

    #[test]
    fn toast_text_cannot_leave_the_script_literal() {
        let script = windows_toast_script("a'b\u{2019}c", "<x>");
        assert!(script.contains("a&apos;b&#8217;c"), "{script}");
        assert!(script.contains("&lt;x&gt;"));
        assert!(script.contains("AppUserModelId\\Lumen"));
    }

    #[test]
    fn folder_dialogs_and_recycle_bin_never_splice_paths_into_scripts() {
        assert!(folder_chooser_for(DesktopOs::Windows, |_| true).is_some());
        let kde = folder_chooser_for(DesktopOs::Linux, |name| name == "kdialog");
        assert_eq!(
            kde.map(|c| args(&c)),
            Some(vec!["--getexistingdirectory".into()])
        );
        assert!(folder_chooser_for(DesktopOs::Linux, |_| false).is_none());
        let command = recycle_command(Path::new("C:\\it's"));
        assert!(!args(&command).iter().any(|arg| arg.contains("it's")));
    }
}
