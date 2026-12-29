//! The global kill-switch chord on Windows: a small PowerShell watcher polling the key state.

use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::{Mutex, PoisonError};

use crate::action::KeyChord;

/// Exits with the process that started it.
const WATCH: &str = r#"
Add-Type @"
using System.Runtime.InteropServices;
public static class LumenState {
  [DllImport("user32.dll")] public static extern short GetAsyncKeyState(int key);
}
"@
$keys = $env:LUMEN_COMPUTER_KEYS -split ',' | ForEach-Object { [int]$_ }
while (Get-Process -Id $env:LUMEN_COMPUTER_PARENT -ErrorAction SilentlyContinue) {
  $down = @($keys | Where-Object { [LumenState]::GetAsyncKeyState($_) -band 0x8000 })
  if ($down.Count -eq $keys.Count) { Set-Content -Path $env:LUMEN_COMPUTER_KILL_FILE -Value engaged }
  Start-Sleep -Milliseconds 40
}
"#;

fn virtual_key(key: &str) -> Option<u32> {
    let mut chars = key.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        return match ch {
            'a'..='z' | '0'..='9' => Some(u32::from(ch.to_ascii_uppercase())),
            ';' => Some(186),
            '=' => Some(187),
            ',' => Some(188),
            '-' => Some(189),
            '.' => Some(190),
            '/' => Some(191),
            _ => None,
        };
    }
    match key {
        "escape" => Some(27),
        "space" => Some(32),
        _ => key
            .strip_prefix('f')
            .and_then(|number| number.parse::<u32>().ok())
            .filter(|number| (1..=12).contains(number))
            .map(|number| 111 + number),
    }
}

/// What a running watcher was started with.
type Chord = (Vec<String>, std::path::PathBuf);

/// Keep one watcher for the current chord: a changed chord stops the old one and starts anew.
fn keep_watching<W>(
    slot: &mut Option<(Chord, W)>,
    wanted: Chord,
    start: impl FnOnce(&Chord) -> Result<W, String>,
    stop: impl FnOnce(W),
) -> Result<(), String> {
    if slot.as_ref().is_some_and(|(running, _)| *running == wanted) {
        return Ok(());
    }
    let watcher = start(&wanted)?;
    if let Some((_, old)) = slot.replace((wanted, watcher)) {
        stop(old);
    }
    Ok(())
}

/// Engage the kill switch whenever `chord` is held; a later call replaces the chord.
pub(crate) fn watch_kill_chord(chord: &KeyChord, kill_file: &Path) -> Result<(), String> {
    static WATCHER: Mutex<Option<(Chord, Child)>> = Mutex::new(None);
    let key = virtual_key(&chord.key)
        .ok_or_else(|| format!("global stop hotkey: unsupported key {}", chord.key))?;
    let mut keys = vec![key.to_string()];
    // As inside Lumen, `cmd` means control outside macOS.
    if chord.modifiers.control || chord.modifiers.meta {
        keys.push("17".to_owned());
    }
    if chord.modifiers.shift {
        keys.push("16".to_owned());
    }
    if chord.modifiers.alt {
        keys.push("18".to_owned());
    }
    keep_watching(
        &mut WATCHER.lock().unwrap_or_else(PoisonError::into_inner),
        (keys, kill_file.to_path_buf()),
        |(keys, kill_file)| {
            lumen_common::proc::command(lumen_common::host::program("powershell"))
                .args(["-NoProfile", "-NonInteractive", "-Command", WATCH])
                .env("LUMEN_COMPUTER_KEYS", keys.join(","))
                .env("LUMEN_COMPUTER_PARENT", std::process::id().to_string())
                .env("LUMEN_COMPUTER_KILL_FILE", kill_file)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|err| format!("global stop hotkey: {err}"))
        },
        |mut old| {
            let _ = old.kill();
            let _ = old.wait();
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_chord_replaces_the_watcher() {
        let mut slot = None;
        let mut stopped = Vec::new();
        for keys in ["a", "a", "b"] {
            let wanted = (vec![keys.to_owned()], std::path::PathBuf::from("kill"));
            keep_watching(
                &mut slot,
                wanted,
                |(keys, _)| Ok(keys.join(",")),
                |old| stopped.push(old),
            )
            .expect("watching");
        }
        assert_eq!(stopped, ["a"]);
        assert_eq!(slot.map(|(_, watcher)| watcher).as_deref(), Some("b"));
    }
}
