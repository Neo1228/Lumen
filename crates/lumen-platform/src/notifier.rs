//! macOS banners whose click comes back to Lumen.
//!
//! `display notification` run by `osascript` belongs to Script Editor, so clicking it opens
//! Script Editor. Banners are posted by a small applet built on first use in the data directory
//! instead: clicking one starts the applet again, which records what to open and brings Lumen
//! forward. macOS does not say which banner was clicked, so a click opens the newest one.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

/// Bump when the applet or its script changes, so an older build is replaced.
const VERSION: &str = "2";
const APPLET: &str = "Lumen Notifier.app";

const APPLET_SOURCE: &str = r#"on run
    my deliver()
end run
on reopen
    my deliver()
end reopen
on deliver()
    set here to POSIX path of (path to me)
    set reply to do shell script "/bin/sh " & quoted form of (here & "Contents/Resources/handle.sh")
    if reply is "" then return
    display notification (paragraph 2 of reply) with title (paragraph 1 of reply)
    delay 1
end deliver
"#;

/// A launch with a queued banner prints it; a launch without one is a click.
const HANDLER: &str = r#"dir=$(cd "$(dirname "$0")/../../.." && pwd)
for post in "$dir"/queue/*; do
  [ -f "$post" ] || continue
  mv "$post" "$dir/taken.$$" 2>/dev/null || continue
  { read -r click; read -r target; read -r title; read -r body; } < "$dir/taken.$$"
  rm -f "$dir/taken.$$"
  printf '%s\n%s\n' "$click" "$target" > "$dir/last"
  printf '%s\n%s\n' "$title" "$body"
  exit 0
done
if [ -f "$dir/last" ]; then
  { read -r click; read -r target; } < "$dir/last"
  printf '%s\n' "$target" > "$click"
fi
/usr/bin/open -b com.lumen.lumen >/dev/null 2>&1
exit 0
"#;

static BUILD: Mutex<()> = Mutex::new(());

fn notify_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("notify")
}

/// Where the applet writes the target of a clicked banner for this window's process.
#[must_use]
pub fn click_file(data_dir: &Path) -> PathBuf {
    notify_dir(data_dir).join(format!("click-{}", std::process::id()))
}

fn quiet(command: &mut Command) -> bool {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn plist(applet: &Path, args: &[&str]) -> bool {
    quiet(
        lumen_common::proc::command("/usr/bin/plutil")
            .args(args)
            .arg(applet.join("Contents/Info.plist")),
    )
}

/// Give the applet Lumen's icon when Lumen runs from its bundle.
fn copy_icon(applet: &Path) {
    let Some(icon) = std::env::current_exe().ok().and_then(|exe| {
        let icon = exe.parent()?.parent()?.join("Resources/Lumen.icns");
        icon.is_file().then_some(icon)
    }) else {
        return;
    };
    let resources = applet.join("Contents/Resources");
    if std::fs::copy(icon, resources.join("applet.icns")).is_ok() {
        // A compiled asset catalog would win over the icon file.
        let _ = std::fs::remove_file(resources.join("Assets.car"));
        plist(applet, &["-remove", "CFBundleIconName"]);
    }
}

/// The applet, building it when missing or out of date. `None` when the tools fail.
fn ensure_applet(data_dir: &Path) -> Option<PathBuf> {
    let _guard = BUILD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = notify_dir(data_dir);
    let applet = dir.join(APPLET);
    let version = dir.join("version");
    if applet.is_dir() && std::fs::read_to_string(&version).is_ok_and(|seen| seen == VERSION) {
        return Some(applet);
    }
    std::fs::create_dir_all(dir.join("queue")).ok()?;
    let source = dir.join("notifier.applescript");
    std::fs::write(&source, APPLET_SOURCE).ok()?;
    let _ = std::fs::remove_dir_all(&applet);
    if !quiet(
        lumen_common::proc::command("/usr/bin/osacompile")
            .arg("-o")
            .arg(&applet)
            .arg(&source),
    ) {
        return None;
    }
    std::fs::write(applet.join("Contents/Resources/handle.sh"), HANDLER).ok()?;
    copy_icon(&applet);
    let ready = plist(&applet, &["-replace", "LSUIElement", "-bool", "true"])
        && plist(
            &applet,
            &[
                "-replace",
                "CFBundleIdentifier",
                "-string",
                "com.lumen.lumen.notifier",
            ],
        )
        // Editing the bundle broke osacompile's signature.
        && quiet(
            lumen_common::proc::command("/usr/bin/codesign")
                .args(["--force", "--sign", "-"])
                .arg(&applet),
        );
    if !ready {
        let _ = std::fs::remove_dir_all(&applet);
        return None;
    }
    std::fs::write(&version, VERSION).ok()?;
    Some(applet)
}

/// Queue one banner. `target` is what a click opens.
fn queue(data_dir: &Path, target: &str, title: &str, body: &str) -> std::io::Result<()> {
    let line = |value: &str| {
        value
            .chars()
            .map(|ch| if ch.is_control() { ' ' } else { ch })
            .collect::<String>()
            .trim()
            .to_owned()
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let name = format!("{stamp}-{}", std::process::id());
    let dir = notify_dir(data_dir);
    let staged = dir.join(&name);
    let mut file = std::fs::File::create(&staged)?;
    writeln!(
        file,
        "{}\n{}\n{}\n{}",
        click_file(data_dir).display(),
        line(target),
        line(title),
        line(body)
    )?;
    std::fs::rename(staged, dir.join("queue").join(name))
}

/// Post one banner through the applet. False when it could not, so the caller can fall back.
/// Blocks on child processes: call only from a worker thread.
#[must_use]
pub fn deliver(data_dir: &Path, target: &str, title: &str, body: &str) -> bool {
    let Some(applet) = ensure_applet(data_dir) else {
        return false;
    };
    queue(data_dir, target, title, body).is_ok()
        && quiet(
            lumen_common::proc::command(lumen_common::host::program("/usr/bin/open"))
                .args(["-n", "-g"])
                .arg(applet),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handle(applet: &Path) -> Option<String> {
        let out = lumen_common::proc::command("/bin/sh")
            .arg(applet.join("Contents/Resources/handle.sh"))
            .output()
            .ok()?;
        Some(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// Builds the real applet and runs its handler; nothing is posted or opened.
    #[test]
    fn a_click_after_a_banner_records_its_target() {
        let data = std::env::temp_dir().join(format!("lumen-notifier-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let applet = ensure_applet(&data).expect("applet builds");
        queue(&data, "session-7", "Title \"q\"", "two\nlines").expect("queued");
        assert_eq!(handle(&applet).as_deref(), Some("Title \"q\"\ntwo lines\n"));
        // Do not let the click branch activate a real app from a test.
        let script = applet.join("Contents/Resources/handle.sh");
        std::fs::write(&script, HANDLER.replace("/usr/bin/open", ":")).expect("stub open");
        assert_eq!(handle(&applet).as_deref(), Some(""));
        let clicked = std::fs::read_to_string(click_file(&data)).expect("click file");
        assert_eq!(clicked.trim(), "session-7");
        let _ = std::fs::remove_dir_all(&data);
    }
}
