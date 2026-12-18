//! Desktop/OS helpers (notifications, opening URLs, program lookup).

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::State;
use crate::status::StatusMessage;

impl State {
    /// Put `text` on the clipboard and report it in the status line as "Copied `what`".
    pub fn copy_text(&mut self, text: &str, what: &str) {
        self.status = StatusMessage::from(if self.clipboard_set(text) {
            format!("Copied {what}")
        } else {
            "Clipboard unavailable".to_owned()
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
    #[cfg(target_os = "macos")]
    {
        let script = format!(
            "display notification {} with title {}",
            apple_script_string(body),
            apple_script_string(title)
        );
        let _ = Command::new("osascript")
            .arg("-e")
            .arg(script)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = Command::new("notify-send")
            .arg(title)
            .arg(body)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(unix))]
    {
        let _ = (title, body);
    }
}

#[cfg(target_os = "macos")]
fn apple_script_string(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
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
        for ok in ["https://example.com", "http://localhost:3000/a?b=1&c=2"] {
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
        assert!(is_windows_safe_url("https://example.com/a?b=1"));
        assert!(is_windows_safe_url("http://localhost:3000"));
    }
}
