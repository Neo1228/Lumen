//! Where a shell is working.
//!
//! Two sources: shells and programs that report it themselves (`OSC 7 ; file://host/path`,
//! read from the byte stream before the emulation sees it, because the emulation drops it) and
//! an operating-system lookup of the shell process for shells that do not report.

use std::path::PathBuf;

/// Longest escape payload kept while scanning; a longer one is not a path report.
const MAX_PAYLOAD: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scan {
    /// Between escapes.
    Ground,
    /// Saw ESC.
    Esc,
    /// Inside `ESC ]`, collecting the payload.
    Osc,
    /// Saw ESC inside the payload (the start of ST).
    OscEsc,
}

/// Incremental reader of `OSC 7` working-directory reports. It keeps its place across chunk
/// boundaries; every other escape sequence is skipped without being stored.
#[derive(Debug)]
pub(super) struct CwdScanner {
    state: Scan,
    payload: Vec<u8>,
    /// More payload arrived than [`MAX_PAYLOAD`]: drop this sequence.
    overflow: bool,
}

impl CwdScanner {
    pub(super) fn new() -> Self {
        Self {
            state: Scan::Ground,
            payload: Vec::new(),
            overflow: false,
        }
    }

    /// Scan `bytes`; the last complete report in them, if any.
    pub(super) fn feed(&mut self, bytes: &[u8]) -> Option<String> {
        let mut found = None;
        let mut index = 0;
        while index < bytes.len() {
            if self.state == Scan::Ground {
                // The common case (plain output) skips straight to the next escape.
                match bytes[index..].iter().position(|&byte| byte == 0x1b) {
                    Some(offset) => index += offset,
                    None => break,
                }
            }
            let byte = bytes[index];
            index += 1;
            self.state = match (self.state, byte) {
                (Scan::Ground | Scan::Esc, 0x1b) => Scan::Esc,
                (Scan::Esc, b']') => {
                    self.payload.clear();
                    self.overflow = false;
                    Scan::Osc
                }
                (Scan::Esc, _) => Scan::Ground,
                (Scan::Osc, 0x07) | (Scan::OscEsc, b'\\') => {
                    if !self.overflow {
                        found = report_path(&self.payload).or(found);
                    }
                    Scan::Ground
                }
                // CAN and SUB abort a sequence.
                (Scan::Osc, 0x18 | 0x1a) => Scan::Ground,
                (Scan::Osc, 0x1b) => Scan::OscEsc,
                // ESC followed by anything but `\` starts another sequence.
                (Scan::OscEsc, 0x1b) => Scan::OscEsc,
                (Scan::OscEsc, b']') => {
                    self.payload.clear();
                    self.overflow = false;
                    Scan::Osc
                }
                (Scan::OscEsc, _) => Scan::Ground,
                (Scan::Osc, byte) => {
                    if self.payload.len() < MAX_PAYLOAD {
                        self.payload.push(byte);
                    } else {
                        self.overflow = true;
                    }
                    Scan::Osc
                }
                (Scan::Ground, _) => Scan::Ground,
            };
        }
        found
    }
}

/// The directory an `OSC` payload (`7;file://host/path`) names.
fn report_path(payload: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(payload).ok()?;
    let uri = text.strip_prefix("7;")?;
    let rest = uri.strip_prefix("file://")?;
    // `file://host/path` or `file:///path`; the host is not needed to show the path.
    let path = &rest[rest.find('/')?..];
    let decoded = percent_decode(path);
    if !decoded.starts_with('/') || decoded.contains('\0') {
        return None;
    }
    // `file:///C:/x` names `C:/x`.
    Some(
        match cfg!(windows).then(|| drive_path(&decoded)).flatten() {
            Some(path) => path.to_owned(),
            None => decoded,
        },
    )
}

/// `C:/x` out of `/C:/x`.
fn drive_path(path: &str) -> Option<&str> {
    let rest = path.strip_prefix('/')?;
    matches!(rest.as_bytes(), [drive, b':', ..] if drive.is_ascii_alphabetic()).then_some(rest)
}

/// `%XX` escapes decoded (invalid ones kept as they are).
pub(super) fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = |at: usize| {
            bytes
                .get(at)
                .and_then(|&byte| char::from(byte).to_digit(16))
                .and_then(|digit| u8::try_from(digit).ok())
        };
        if bytes[index] == b'%'
            && let (Some(high), Some(low)) = (hex(index + 1), hex(index + 2))
        {
            out.push(high << 4 | low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `lsof` output is bounded in time and bytes: a wedged process listing must not stall the
/// worker that asked for the shell's directory.
#[cfg(all(unix, not(target_os = "linux")))]
fn lsof_cwd(pid: u32) -> Option<PathBuf> {
    use std::process::Stdio;
    use std::time::Duration;

    use lumen_core::proc::{self, CaptureLimits, WaitOutcome};

    const LSOF_TIMEOUT: Duration = Duration::from_secs(2);
    const LSOF_MAX_BYTES: usize = 64 * 1024;
    const LSOF_GRACE: Duration = Duration::from_millis(100);

    let mut command = proc::command("lsof");
    command
        .args(["-a", "-d", "cwd", "-Fn", "-p", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = proc::spawn_group(&mut command).ok()?;
    let captured = proc::capture(
        &mut child,
        CaptureLimits {
            timeout: LSOF_TIMEOUT,
            max_bytes: LSOF_MAX_BYTES,
            grace: LSOF_GRACE,
            timeout_grace: LSOF_GRACE,
        },
    );
    if !matches!(captured.outcome, WaitOutcome::Exited(status) if status.success()) {
        return None;
    }
    // `-F` output: `p<pid>`, `fcwd`, then `n<path>`.
    String::from_utf8_lossy(&captured.stdout)
        .lines()
        .find_map(|line| line.strip_prefix('n'))
        .filter(|path| path.starts_with('/'))
        .map(PathBuf::from)
}

/// The current directory of process `pid`, asked of the operating system. Blocks (a process
/// listing on macOS), so call it from a worker.
pub fn process_cwd(pid: u32) -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        lsof_cwd(pid)
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(chunks: &[&[u8]]) -> Option<String> {
        let mut scanner = CwdScanner::new();
        chunks
            .iter()
            .fold(None, |last, chunk| scanner.feed(chunk).or(last))
    }

    #[test]
    fn reads_bel_and_st_terminated_reports() {
        assert_eq!(
            scan(&[b"x\x1b]7;file://host/Users/me/proj\x07$ "]),
            Some("/Users/me/proj".into())
        );
        assert_eq!(
            scan(&[b"\x1b]7;file:///tmp/a%20b\x1b\\"]),
            Some("/tmp/a b".into())
        );
    }

    #[test]
    fn the_last_report_wins_and_other_sequences_are_ignored() {
        let bytes =
            b"\x1b]0;title\x07\x1b[31mred\x1b[0m\x1b]7;file:///one\x07\x1b]7;file:///two\x07";
        assert_eq!(scan(&[bytes]), Some("/two".into()));
        assert_eq!(scan(&[b"\x1b]7;http://x/y\x07"]), None);
        assert_eq!(scan(&[b"\x1b]7;file://nopath\x07"]), None);
    }

    #[test]
    fn a_report_split_across_chunks_is_still_read() {
        assert_eq!(
            scan(&[b"\x1b", b"]7;file:///va", b"r/log\x1b", b"\\done"]),
            Some("/var/log".into())
        );
        let whole = b"\x1b]7;file:///a/b\x07";
        for cut in 1..whole.len() {
            assert_eq!(
                scan(&[&whole[..cut], &whole[cut..]]),
                Some("/a/b".into()),
                "cut at {cut}"
            );
        }
    }

    #[test]
    fn oversized_or_aborted_payloads_are_dropped() {
        let mut long = b"\x1b]7;file:///".to_vec();
        long.extend(std::iter::repeat_n(b'a', MAX_PAYLOAD + 10));
        long.push(0x07);
        assert_eq!(scan(&[&long]), None);
        assert_eq!(scan(&[b"\x1b]7;file:///x\x18y\x07"]), None);
        // The scanner recovers for the next report.
        let mut scanner = CwdScanner::new();
        assert_eq!(scanner.feed(&long), None);
        assert_eq!(scanner.feed(b"\x1b]7;file:///ok\x07"), Some("/ok".into()));
    }

    #[test]
    fn a_drive_report_loses_the_leading_slash() {
        assert_eq!(drive_path("/C:/Users/me"), Some("C:/Users/me"));
        assert_eq!(drive_path("/var/log"), None);
        assert_eq!(drive_path("C:/x"), None);
    }

    #[test]
    fn percent_escapes_decode_and_bad_ones_stay() {
        assert_eq!(percent_decode("/a%20b%C3%A9"), "/a bé");
        assert_eq!(percent_decode("/100%"), "/100%");
        assert_eq!(percent_decode("/%zz"), "/%zz");
    }

    #[cfg(unix)]
    #[test]
    fn the_cwd_of_this_process_is_found_by_pid() {
        let Ok(here) = std::env::current_dir() else {
            return;
        };
        let Some(found) = process_cwd(std::process::id()) else {
            return;
        };
        assert_eq!(
            lumen_core::paths::canonicalize(found).ok(),
            lumen_core::paths::canonicalize(here).ok()
        );
    }
}
