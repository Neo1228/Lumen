//! Put selected files on the OS clipboard as file URLs, without a shell.
//!
//! macOS uses `osascript` with `POSIX file` items; Linux uses `wl-copy` and a
//! `text/uri-list` payload on stdin; Windows calls `Set-Clipboard -LiteralPath` in
//! PowerShell with the paths as separate arguments.

use std::path::Path;

/// Host platform the command is built for (tests pin each one).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ClipboardPlatform {
    MacOs,
    Linux,
    Windows,
}

/// The host platform this build runs on.
#[must_use]
pub(super) const fn host_platform() -> ClipboardPlatform {
    if cfg!(target_os = "macos") {
        ClipboardPlatform::MacOs
    } else if cfg!(windows) {
        ClipboardPlatform::Windows
    } else {
        ClipboardPlatform::Linux
    }
}

/// A ready-to-spawn process writing file items to the clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FileClipboardCommand {
    pub program: String,
    pub args: Vec<String>,
    /// Bytes written to the process stdin before it is awaited.
    pub stdin: Option<Vec<u8>>,
}

/// Percent-encode a path for a `file://` URI, keeping `/` and unreserved characters.
#[must_use]
pub(super) fn file_uri(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file://");
    if !text.starts_with('/') {
        out.push('/');
    }
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                out.push(char::from(byte));
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Build the command for `paths`, or `None` when there are no files.
#[must_use]
pub(super) fn file_clipboard_command(
    paths: &[&Path],
    platform: ClipboardPlatform,
) -> Option<FileClipboardCommand> {
    if paths.is_empty() {
        return None;
    }
    match platform {
        ClipboardPlatform::MacOs => {
            let script = "on run argv\nset itemsList to {}\nrepeat with p in argv\nset end of itemsList to (POSIX file p)\nend repeat\nset the clipboard to itemsList\nend run";
            let mut args = vec!["-e".to_owned(), script.to_owned()];
            args.extend(paths.iter().map(|path| path.to_string_lossy().into_owned()));
            Some(FileClipboardCommand {
                program: "osascript".to_owned(),
                args,
                stdin: None,
            })
        }
        ClipboardPlatform::Linux => {
            let mut payload = String::new();
            for path in paths {
                payload.push_str(&file_uri(path));
                payload.push_str("\r\n");
            }
            Some(FileClipboardCommand {
                program: "wl-copy".to_owned(),
                args: vec!["--type".to_owned(), "text/uri-list".to_owned()],
                stdin: Some(payload.into_bytes()),
            })
        }
        ClipboardPlatform::Windows => {
            // `-Command` joins the remaining arguments into the script, so each path is a
            // quoted literal inside it and never a separate argument.
            let literals: Vec<String> = paths
                .iter()
                .map(|path| powershell_literal(&path.to_string_lossy()))
                .collect();
            let args = vec![
                "-NoProfile".to_owned(),
                "-NonInteractive".to_owned(),
                "-Command".to_owned(),
                format!("Set-Clipboard -LiteralPath {}", literals.join(",")),
            ];
            Some(FileClipboardCommand {
                program: "powershell".to_owned(),
                args,
                stdin: None,
            })
        }
    }
}

/// A single-quoted PowerShell string; typographic quotes end such a string too.
fn powershell_literal(text: &str) -> String {
    let mut out = String::from("'");
    for ch in text.chars() {
        if matches!(ch, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}') {
            out.push(ch);
        }
        out.push(ch);
    }
    out.push('\'');
    out
}

/// Run `command` with a bounded wait; returns whether the clipboard tool succeeded.
pub(super) fn run_file_clipboard(command: &FileClipboardCommand) -> Result<(), String> {
    use std::io::Write;
    use std::process::Stdio;
    use std::time::Duration;

    use lumen_core::proc::{WaitOutcome, wait_bounded};

    let mut child = lumen_common::proc::command(lumen_common::host::program(&command.program))
        .args(&command.args)
        .stdin(if command.stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("{}: {err}", command.program))?;
    if let Some(bytes) = &command.stdin
        && let Some(mut stdin) = child.stdin.take()
    {
        let _ = stdin.write_all(bytes);
    }
    match wait_bounded(&mut child, Duration::from_secs(3)) {
        WaitOutcome::Exited(status) if status.success() => Ok(()),
        WaitOutcome::Exited(status) => Err(format!("{} exited with {status}", command.program)),
        WaitOutcome::TimedOut => Err(format!("{} timed out", command.program)),
        WaitOutcome::Failed(err) => Err(format!("{}: {err}", command.program)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_passes_posix_file_items_as_argv_without_shell_interpolation() {
        let paths = [Path::new("/w/a b.txt"), Path::new("/w/\"q\".txt")];
        let command = file_clipboard_command(&paths, ClipboardPlatform::MacOs).expect("command");
        assert_eq!(command.program, "osascript");
        assert!(
            command.args.contains(&"POSIX file".to_owned())
                || command.args[1].contains("POSIX file")
        );
        assert!(command.args.contains(&"/w/a b.txt".to_owned()));
        assert!(command.args.contains(&"/w/\"q\".txt".to_owned()));
        assert!(command.stdin.is_none());
    }

    #[test]
    fn linux_writes_a_uri_list_on_stdin() {
        let paths = [Path::new("/w/a b.txt"), Path::new("/w/한.txt")];
        let command = file_clipboard_command(&paths, ClipboardPlatform::Linux).expect("command");
        assert_eq!(command.program, "wl-copy");
        assert_eq!(command.args, ["--type", "text/uri-list"]);
        let payload = String::from_utf8(command.stdin.expect("stdin")).expect("utf8");
        assert_eq!(
            payload,
            "file:///w/a%20b.txt\r\nfile:///w/%ED%95%9C.txt\r\n"
        );
    }

    #[test]
    fn windows_uses_literal_paths_and_no_stdin() {
        let paths = [Path::new(r"C:\w\one.txt"), Path::new(r"C:\w\a;calc's.exe")];
        let command = file_clipboard_command(&paths, ClipboardPlatform::Windows).expect("command");
        assert_eq!(command.program, "powershell");
        assert_eq!(
            command.args.last().map(String::as_str),
            Some(r"Set-Clipboard -LiteralPath 'C:\w\one.txt','C:\w\a;calc''s.exe'")
        );
        assert_eq!(command.args.len(), 4, "no path is a separate argument");
        assert!(command.stdin.is_none());
    }

    #[test]
    fn file_uri_encodes_spaces_and_keeps_slashes() {
        assert_eq!(
            file_uri(Path::new("/a/b c#d.txt")),
            "file:///a/b%20c%23d.txt"
        );
    }
}
