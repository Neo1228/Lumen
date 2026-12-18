//! Put a captured screenshot (PNG file) on the system clipboard without extra
//! crates: platform utilities (`osascript`, `wl-copy`/`xclip`, PowerShell).

use crate::error::IntegrationsError;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

#[cfg(any(test, target_os = "macos"))]
fn escape_applescript(path: &str) -> String {
    path.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(any(test, target_os = "windows"))]
fn escape_powershell(path: &str) -> String {
    path.replace('\'', "''")
}

/// Validate a PNG file before handing it to the platform tool. Only the signature is read: the
/// file reaches the clipboard tool by path, so its size never enters our memory.
fn checked_png(path: &Path) -> Result<String, IntegrationsError> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let file = fs::File::open(path).map_err(|err| format!("screenshot file unreadable: {err}"))?;
    let mut head = [0u8; SIGNATURE.len()];
    if file
        .take(SIGNATURE.len() as u64)
        .read_exact(&mut head)
        .is_err()
        || head != SIGNATURE
    {
        return Err("screenshot file is not a PNG".to_owned().into());
    }
    let text = path
        .to_str()
        .ok_or_else(|| "screenshot path is not valid UTF-8".to_owned())?;
    Ok(text.to_owned())
}

#[cfg(target_os = "macos")]
fn platform_copy(path: &str) -> Result<(), IntegrationsError> {
    let script = format!(
        "set the clipboard to (read (POSIX file \"{}\") as «class PNGf»)",
        escape_applescript(path)
    );
    let status = Command::new("osascript")
        .arg("-e")
        .arg(script)
        .stdin(Stdio::null())
        .status()
        .map_err(|err| format!("osascript unavailable: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("osascript could not copy image to clipboard ({status})").into())
    }
}

#[cfg(target_os = "linux")]
fn platform_copy(path: &str) -> Result<(), IntegrationsError> {
    // Try wl-copy with the file on stdin, then xclip with a file argument.
    let wl = Command::new("sh")
        .arg("-c")
        .arg(format!(
            "wl-copy --type image/png < '{}'",
            path.replace('\'', "'\\''")
        ))
        .stdin(Stdio::null())
        .status();
    if wl.is_ok_and(|status| status.success()) {
        return Ok(());
    }
    let xclip = Command::new("xclip")
        .args(["-selection", "clipboard", "-t", "image/png", "-i", path])
        .stdin(Stdio::null())
        .status()
        .map_err(|err| format!("neither wl-copy nor xclip is available: {err}"))?;
    if xclip.success() {
        Ok(())
    } else {
        Err(format!("xclip could not copy image to clipboard ({xclip})").into())
    }
}

#[cfg(target_os = "windows")]
fn platform_copy(path: &str) -> Result<(), IntegrationsError> {
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms; Add-Type -AssemblyName System.Drawing; $img = [System.Drawing.Image]::FromFile('{}'); [System.Windows.Forms.Clipboard]::SetImage($img); $img.Dispose()",
        escape_powershell(path)
    );
    let status = Command::new("powershell")
        .args(["-NoProfile", "-STA", "-Command", &script])
        .stdin(Stdio::null())
        .status()
        .map_err(|err| format!("powershell unavailable: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "powershell could not copy image to clipboard ({status})"
        )
        .into())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn platform_copy(_path: &str) -> Result<(), IntegrationsError> {
    Err("clipboard image copy is not supported on this platform".to_owned().into())
}

/// Copy the PNG at `path` to the system clipboard as an image.
pub fn copy_image_to_clipboard(path: &Path) -> Result<(), IntegrationsError> {
    let text = checked_png(path)?;
    platform_copy(&text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::tests::temp_dir;

    #[test]
    fn escapes_script_arguments() {
        assert_eq!(escape_applescript(r#"a"b"#), r#"a\"b"#);
        assert_eq!(escape_applescript(r"a\b"), r"a\\b");
        assert_eq!(escape_powershell("it's"), "it''s");
    }

    #[test]
    fn rejects_missing_and_non_png_files_before_touching_the_clipboard() -> Result<(), String> {
        let tmp = temp_dir("clip")?;
        let missing = tmp.join("missing.png");
        let err = copy_image_to_clipboard(&missing)
            .err()
            .map(|err| err.to_string())
            .unwrap_or_default();
        assert!(err.starts_with("screenshot file unreadable"), "{err}");
        let fake = tmp.join("fake.png");
        fs::write(&fake, b"not a png").map_err(|err| err.to_string())?;
        let err = copy_image_to_clipboard(&fake)
            .err()
            .map(|err| err.to_string())
            .unwrap_or_default();
        assert_eq!(err, "screenshot file is not a PNG");
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }
}
