//! Clipboard image paste: an optional platform command exports the clipboard image to a temp
//! PNG (macOS `osascript`, Linux `wl-paste` / `xclip`, Windows PowerShell) on a worker thread,
//! and the polled result becomes a staged composer image.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use lumen_provider::{MAX_IMAGES_PER_MESSAGE, attachment_from_bytes};

use crate::State;
use crate::status::StatusMessage;

/// How the worker invokes an external clipboard image exporter.
#[derive(Clone, Debug)]
pub(crate) struct PasteProgram {
    pub(crate) program: String,
    pub(crate) args: Vec<String>,
    /// The command writes raw image bytes to stdout instead of a temp file.
    pub(crate) captures_stdout: bool,
    /// Extra environment variables (used for the Windows output path).
    pub(crate) env: Vec<(String, String)>,
}

/// Pending clipboard image export.
#[derive(Default)]
pub(crate) struct ClipboardImage {
    rx: Option<Receiver<Result<Option<Vec<u8>>, String>>>,
    /// The export belongs to a terminal paste (path typed) instead of a composer attachment.
    terminal: bool,
    /// Test seam: an explicit program, or `Some(None)` for "no tool installed".
    #[cfg(all(test, unix))]
    test_program: Option<Option<PasteProgram>>,
}

/// Why a platform clipboard command is unavailable.
const NO_TOOL: &str = "No image clipboard tool found";

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// First executable named `program` in `path_var`, honouring Windows `.exe` suffixes.
fn find_program_in(path_var: Option<&std::ffi::OsStr>, program: &str) -> Option<PathBuf> {
    let path_var = path_var?;
    for dir in std::env::split_paths(path_var) {
        let direct = dir.join(program);
        if direct.is_file() {
            return Some(direct);
        }
        #[cfg(windows)]
        for suffix in [".exe", ".EXE", ".cmd", ".bat"] {
            let candidate = dir.join(format!("{program}{suffix}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn find_program(program: &str) -> Option<PathBuf> {
    find_program_in(std::env::var_os("PATH").as_deref(), program)
}

#[cfg(target_os = "macos")]
const MAC_SCRIPT: &str = "on run argv\n\
set outPath to item 1 of argv\n\
try\n\
set pngData to the clipboard as «class PNGf»\n\
on error\n\
error number -128\n\
end try\n\
set outFile to open for access (POSIX file outPath) with write permission\n\
set eof outFile to 0\n\
write pngData to outFile\n\
close access outFile\n\
end run";

/// Detect the platform command for the current clipboard. Each candidate is optional: when no
/// tool is installed the paste reports that instead of failing.
fn detect_program() -> Option<PasteProgram> {
    let temp = temp_png_path();
    #[cfg(target_os = "macos")]
    {
        let osascript = find_program("osascript")?;
        Some(PasteProgram {
            program: osascript.display().to_string(),
            args: vec![
                "-e".to_string(),
                MAC_SCRIPT.to_string(),
                temp.display().to_string(),
            ],
            captures_stdout: false,
            env: Vec::new(),
        })
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(wl_paste) = find_program("wl-paste") {
            return Some(PasteProgram {
                program: wl_paste.display().to_string(),
                args: vec![
                    "--no-newline".to_string(),
                    "--type".to_string(),
                    "image/png".to_string(),
                ],
                captures_stdout: true,
                env: Vec::new(),
            });
        }
        if let Some(xclip) = find_program("xclip") {
            return Some(PasteProgram {
                program: xclip.display().to_string(),
                args: vec![
                    "-selection".to_string(),
                    "clipboard".to_string(),
                    "-t".to_string(),
                    "image/png".to_string(),
                    "-o".to_string(),
                ],
                captures_stdout: true,
                env: Vec::new(),
            });
        }
        let _ = temp;
        None
    }
    #[cfg(target_os = "windows")]
    {
        let powershell = find_program("powershell").or_else(|| find_program("pwsh"))?;
        let script = "Add-Type -AssemblyName System.Windows.Forms; \
Add-Type -AssemblyName System.Drawing; \
$img = [System.Windows.Forms.Clipboard]::GetImage(); \
if ($img -ne $null) { $img.Save($env:LUMEN_CLIP_OUT, [System.Drawing.Imaging.ImageFormat]::Png) }";
        Some(PasteProgram {
            program: powershell.display().to_string(),
            args: vec![
                "-NoProfile".to_string(),
                "-NonInteractive".to_string(),
                "-STA".to_string(),
                "-Command".to_string(),
                script.to_string(),
            ],
            captures_stdout: false,
            env: vec![("LUMEN_CLIP_OUT".to_string(), temp.display().to_string())],
        })
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = temp;
        None
    }
}

fn temp_png_path() -> PathBuf {
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "lumen-clipboard-{}-{sequence}.png",
        std::process::id()
    ))
}

/// Run the exporter and return image bytes, `None` when the clipboard has no image.
fn export(program: &PasteProgram) -> Result<Option<Vec<u8>>, String> {
    let mut command = Command::new(&program.program);
    command
        .args(&program.args)
        .stdin(Stdio::null())
        .stdout(if program.captures_stdout {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stderr(Stdio::null());
    for (key, value) in &program.env {
        command.env(key, value);
    }
    let temp = if program.captures_stdout {
        None
    } else {
        let path = program
            .args
            .last()
            .map(PathBuf::from)
            .unwrap_or_else(temp_png_path);
        let _ = fs::remove_file(&path);
        Some(path)
    };
    let output = command
        .output()
        .map_err(|err| format!("clipboard tool failed to start: {err}"))?;
    if !output.status.success() {
        return Ok(None);
    }
    if program.captures_stdout {
        let bytes = output.stdout;
        if bytes.is_empty() || bytes.len() > lumen_provider::MAX_IMAGE_BYTES {
            return Ok(None);
        }
        return Ok(Some(bytes));
    }
    let Some(path) = temp else {
        return Ok(None);
    };
    let result = match fs::metadata(&path) {
        Ok(meta)
            if meta.is_file()
                && meta.len() > 0
                && meta.len() <= lumen_provider::MAX_IMAGE_BYTES as u64 =>
        {
            fs::read(&path).ok().filter(|bytes| !bytes.is_empty())
        }
        _ => None,
    };
    let _ = fs::remove_file(&path);
    Ok(result)
}

impl State {
    /// True while a clipboard image export is in flight.
    pub(crate) fn clipboard_image_pending(&self) -> bool {
        self.clipboard_image.rx.is_some()
    }

    #[cfg(all(test, unix))]
    pub(crate) fn set_clipboard_image_program(&mut self, program: Option<PasteProgram>) {
        self.clipboard_image.test_program = Some(program);
    }

    /// Request the clipboard image off the UI thread; the polled result stages a composer image.
    pub fn paste_clipboard_image(&mut self) {
        self.start_clipboard_image_export(false);
    }

    /// Request the clipboard image for a terminal paste: the polled result saves a temp PNG and
    /// types its path at the prompt.
    pub(crate) fn start_terminal_image_paste(&mut self) {
        self.start_clipboard_image_export(true);
    }

    fn start_clipboard_image_export(&mut self, terminal: bool) {
        if self.clipboard_image.rx.is_some() {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.reading_clipboard_image"));
            return;
        }
        #[cfg(all(test, unix))]
        let program = match self.clipboard_image.test_program.clone() {
            Some(program) => program,
            None => detect_program(),
        };
        #[cfg(not(all(test, unix)))]
        let program = detect_program();
        let Some(program) = program else {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.no_tool_install_one_for_image_paste_or_attach_an_image_file",
                &[(
                    "NO_TOOL",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&NO_TOOL)),
                )],
            ));
            return;
        };
        let (tx, rx) = mpsc::channel();
        let spawned = thread::Builder::new()
            .name("lumen-clipboard-image".to_string())
            .spawn(move || {
                let _ = tx.send(export(&program));
            });
        if spawned.is_err() {
            self.status = StatusMessage::error(crate::i18n::tr(
                "state.msg.could_not_start_clipboard_image_reader",
            ));
            return;
        }
        self.clipboard_image.rx = Some(rx);
        self.clipboard_image.terminal = terminal;
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.reading_clipboard_image"));
    }

    /// Poll a finished clipboard image export; true when the result changed visible state.
    pub(crate) fn poll_clipboard_image(&mut self) -> bool {
        let Some(rx) = self.clipboard_image.rx.as_ref() else {
            return false;
        };
        let outcome = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => {
                self.clipboard_image.rx = None;
                self.status = StatusMessage::error(crate::i18n::tr(
                    "state.msg.clipboard_image_reader_stopped",
                ));
                return true;
            }
        };
        self.clipboard_image.rx = None;
        let to_terminal = std::mem::take(&mut self.clipboard_image.terminal);
        match outcome {
            Ok(Some(bytes)) if to_terminal => {
                self.terminal_paste_image_bytes(&bytes, "pasted image");
                true
            }
            Ok(Some(bytes)) => {
                if self.pending_images.len() >= MAX_IMAGES_PER_MESSAGE {
                    self.status = StatusMessage::info(crate::i18n::tr_args(
                        "state.msg.at_most_max_images_per_message_images_per_message",
                        &[(
                            "MAX_IMAGES_PER_MESSAGE",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(
                                &MAX_IMAGES_PER_MESSAGE,
                            )),
                        )],
                    ));
                    return true;
                }
                match attachment_from_bytes("pasted image", &bytes) {
                    Ok(image) => {
                        self.pending_images.push(image);
                        self.set_focus(crate::types::FocusArea::Chat);
                        self.status = StatusMessage::success(crate::i18n::tr(
                            "state.msg.pasted_image_from_clipboard",
                        ));
                        self.mark_dirty();
                    }
                    Err(reason) => {
                        self.status = StatusMessage::info(crate::i18n::tr_args(
                            "state.msg.image_not_attached_reason",
                            &[(
                                "reason",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&reason)),
                            )],
                        ));
                    }
                }
                true
            }
            Ok(None) => {
                self.status =
                    StatusMessage::info(crate::i18n::tr("state.msg.clipboard_holds_no_image"));
                true
            }
            Err(error) => {
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.clipboard_image_paste_failed_error",
                    &[(
                        "error",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&error)),
                    )],
                ));
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_core::testutil::TestDir;

    #[test]
    fn path_detection_finds_trimmed_entry_that_is_a_file() {
        let dir = TestDir::with_prefix("lumen-clip-detect", "path");
        let bin = dir.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let tool = bin.join("wl-paste");
        fs::write(&tool, b"#!/bin/sh\nexit 0\n").unwrap();
        let path = format!("{}:{}", dir.join("missing").display(), bin.display());
        let found = find_program_in(Some(std::ffi::OsStr::new(&path)), "wl-paste");
        assert_eq!(found.as_deref(), Some(tool.as_path()));
        assert!(find_program_in(Some(std::ffi::OsStr::new(&path)), "xclip").is_none());
        assert!(find_program_in(None, "osascript").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn pasted_clipboard_png_is_exported_off_thread_and_staged() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TestDir::with_prefix("lumen-clip-paste", "png");
        let script = dir.join("export-png.sh");
        fs::write(
            &script,
            b"#!/bin/sh\nprintf '\\211PNG\\r\\n\\032\\nclip' > \"$1\"\n",
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let out = dir.join("out.png");
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_clipboard_image_program(Some(PasteProgram {
            program: "/bin/sh".to_string(),
            args: vec![script.display().to_string(), out.display().to_string()],
            captures_stdout: false,
            env: Vec::new(),
        }));
        state.paste_clipboard_image();
        assert!(state.clipboard_image_pending());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while state.pending_images().is_empty() {
            state.tick();
            if std::time::Instant::now() >= deadline {
                break;
            }
            thread::sleep(std::time::Duration::from_millis(4));
        }
        assert_eq!(state.pending_images().len(), 1);
        assert_eq!(state.pending_images()[0].name, "pasted image");
        assert_eq!(state.pending_images()[0].media_type, "image/png");
        assert!(!out.exists(), "temp export file is removed");
    }

    #[cfg(unix)]
    #[test]
    fn empty_clipboard_reports_no_image_and_missing_tool_is_optional() {
        let dir = TestDir::with_prefix("lumen-clip-empty", "none");
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_clipboard_image_program(None);
        state.paste_clipboard_image();
        assert!(!state.clipboard_image_pending());
        state.set_clipboard_image_program(Some(PasteProgram {
            program: "/bin/sh".to_string(),
            args: vec!["-c".to_string(), "exit 0".to_string()],
            captures_stdout: false,
            env: Vec::new(),
        }));
        state.paste_clipboard_image();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while state.clipboard_image_pending() {
            state.tick();
            if std::time::Instant::now() >= deadline {
                break;
            }
            thread::sleep(std::time::Duration::from_millis(4));
        }
        assert!(state.pending_images().is_empty());
        assert!(
            state.status.text().contains("no image"),
            "{}",
            state.status.text()
        );
    }
}
