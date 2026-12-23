//! The global kill-switch chord on Windows: a small PowerShell watcher polling the key state.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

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

/// Engage the kill switch whenever `chord` is held. The first call fixes the chord.
pub(crate) fn watch_kill_chord(chord: &KeyChord, kill_file: &Path) -> Result<(), String> {
    static STARTED: OnceLock<Result<(), String>> = OnceLock::new();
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
    STARTED
        .get_or_init(|| {
            Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", WATCH])
                .env("LUMEN_COMPUTER_KEYS", keys.join(","))
                .env("LUMEN_COMPUTER_PARENT", std::process::id().to_string())
                .env("LUMEN_COMPUTER_KILL_FILE", kill_file)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map(drop)
                .map_err(|err| format!("global stop hotkey: {err}"))
        })
        .clone()
}
