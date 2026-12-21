//! Desktop actions, key chords, per-OS blocked shortcuts and SendKeys translation.

use serde::{Deserialize, Serialize};

/// Operating system whose helper binaries are used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetOs {
    MacOs,
    Linux,
    Windows,
}

impl TargetOs {
    /// The OS this build runs on.
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::MacOs => "macOS",
            Self::Linux => "Linux",
            Self::Windows => "Windows",
        }
    }
}

/// Mouse button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    #[default]
    Left,
    Right,
    Middle,
}

/// Keyboard modifiers held during an action.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modifiers {
    #[serde(default)]
    pub control: bool,
    #[serde(default)]
    pub alt: bool,
    #[serde(default)]
    pub shift: bool,
    #[serde(default)]
    pub meta: bool,
}

impl Modifiers {
    pub const NONE: Self = Self {
        control: false,
        alt: false,
        shift: false,
        meta: false,
    };

    /// Parse modifiers from a comma or plus separated list (`ctrl`, `shift`, `alt`, `cmd`, `meta`).
    pub fn parse(raw: &str) -> Result<Self, String> {
        let mut modifiers = Self::default();
        for part in raw
            .split([',', '+'])
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "ctl" => modifiers.control = true,
                "alt" | "option" | "opt" => modifiers.alt = true,
                "shift" => modifiers.shift = true,
                "cmd" | "command" | "meta" | "super" | "win" => modifiers.meta = true,
                other => return Err(format!("unknown modifier: {other}")),
            }
        }
        Ok(modifiers)
    }

    pub const fn any(self) -> bool {
        self.control || self.alt || self.shift || self.meta
    }
}

/// A key with optional modifiers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyChord {
    pub modifiers: Modifiers,
    /// Normalised key name (`a`, `return`, `tab`, `f5`, `arrowup`, ...).
    pub key: String,
}

impl KeyChord {
    /// Parse `ctrl+shift+t`, `cmd+q` or a bare key name.
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("key chord is empty".to_owned());
        }
        let mut parts: Vec<&str> = trimmed.split('+').map(str::trim).collect();
        let key = parts.pop().unwrap_or_default();
        let modifiers = Modifiers::parse(&parts.join("+"))?;
        let key = normalize_key(key)?;
        Ok(Self { modifiers, key })
    }

    /// Canonical text used by the blocked-shortcut tables.
    pub fn canonical(&self) -> String {
        let mut parts = Vec::new();
        if self.modifiers.meta {
            parts.push("cmd");
        }
        if self.modifiers.control {
            parts.push("ctrl");
        }
        if self.modifiers.alt {
            parts.push("alt");
        }
        if self.modifiers.shift {
            parts.push("shift");
        }
        parts.push(self.key.as_str());
        parts.join("+")
    }
}

fn normalize_key(raw: &str) -> Result<String, String> {
    let lower = raw.trim().to_ascii_lowercase();
    let mapped = match lower.as_str() {
        "" => return Err("key name is empty".to_owned()),
        "enter" | "return" => "return",
        "esc" | "escape" => "escape",
        "del" | "delete" | "backspace" => "delete",
        "space" | "spacebar" => "space",
        "tab" => "tab",
        "up" | "arrowup" => "arrowup",
        "down" | "arrowdown" => "arrowdown",
        "left" | "arrowleft" => "arrowleft",
        "right" | "arrowright" => "arrowright",
        "home" => "home",
        "end" => "end",
        "pageup" | "pgup" => "pageup",
        "pagedown" | "pgdn" => "pagedown",
        "f1" => "f1",
        "f2" => "f2",
        "f3" => "f3",
        "f4" => "f4",
        "f5" => "f5",
        "f6" => "f6",
        "f7" => "f7",
        "f8" => "f8",
        "f9" => "f9",
        "f10" => "f10",
        "f11" => "f11",
        "f12" => "f12",
        other if other.chars().count() == 1 => other,
        other => return Err(format!("unknown key: {other}")),
    };
    Ok(mapped.to_owned())
}

/// Region of the screen in logical points.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Region {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// One desktop action requested by an agent.
#[derive(Clone, Debug, PartialEq)]
pub enum ComputerAction {
    Screenshot {
        region: Option<Region>,
    },
    MouseMove {
        x: f64,
        y: f64,
    },
    Click {
        x: f64,
        y: f64,
        button: Button,
        count: u8,
        modifiers: Modifiers,
    },
    Drag {
        from_x: f64,
        from_y: f64,
        to_x: f64,
        to_y: f64,
        button: Button,
        modifiers: Modifiers,
    },
    Type {
        text: String,
    },
    Key {
        chord: KeyChord,
    },
    Scroll {
        x: f64,
        y: f64,
        delta_x: i32,
        delta_y: i32,
    },
}

impl ComputerAction {
    /// Short tool-visible name of the action.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Screenshot { .. } => "screenshot",
            Self::MouseMove { .. } => "mouse_move",
            Self::Click { .. } => "click",
            Self::Drag { .. } => "drag",
            Self::Type { .. } => "type",
            Self::Key { .. } => "key",
            Self::Scroll { .. } => "scroll",
        }
    }

    /// Read-only actions do not need per-action approval.
    pub const fn is_read_only(&self) -> bool {
        matches!(self, Self::Screenshot { .. })
    }
}

/// Shortcuts that would lock, log out or force-quit the desktop, per OS.
#[must_use]
pub fn blocked_shortcut(os: TargetOs, chord: &KeyChord) -> Option<&'static str> {
    let canonical = chord.canonical();
    let (table, effect): (&[&str], &str) = match os {
        TargetOs::MacOs => (
            &[
                "cmd+ctrl+q",
                "cmd+alt+escape",
                "cmd+shift+alt+escape",
                "cmd+shift+q",
                "cmd+shift+alt+q",
                "ctrl+cmd+q",
            ],
            "would lock the screen or force quit applications on macOS",
        ),
        TargetOs::Windows => (
            &["ctrl+alt+delete", "cmd+l", "cmd+d", "alt+f4"],
            "would lock, sign out or close the active window on Windows",
        ),
        TargetOs::Linux => (
            &["ctrl+alt+delete", "ctrl+alt+l", "alt+sysrq"],
            "would lock or sign out the desktop session on Linux",
        ),
    };
    // macOS allows cmd+ctrl+q and ctrl+cmd+q as the same combination.
    let alt = if chord.modifiers.meta && chord.modifiers.control {
        Some(chord.canonical().replace("cmd+ctrl+", "ctrl+cmd+"))
    } else {
        None
    };
    if table.contains(&canonical.as_str()) || alt.as_deref().is_some_and(|alt| table.contains(&alt))
    {
        Some(effect)
    } else {
        None
    }
}

/// Windows Forms SendKeys text for a key chord (`{TAB}`, `^+t`, `%{F4}`).
pub fn sendkeys_chord(chord: &KeyChord) -> Result<String, String> {
    let key = match chord.key.as_str() {
        "return" => "{ENTER}".to_owned(),
        "tab" => "{TAB}".to_owned(),
        "escape" => "{ESC}".to_owned(),
        "delete" => "{DEL}".to_owned(),
        "space" => " ".to_owned(),
        "arrowup" => "{UP}".to_owned(),
        "arrowdown" => "{DOWN}".to_owned(),
        "arrowleft" => "{LEFT}".to_owned(),
        "arrowright" => "{RIGHT}".to_owned(),
        "home" => "{HOME}".to_owned(),
        "end" => "{END}".to_owned(),
        "pageup" => "{PGUP}".to_owned(),
        "pagedown" => "{PGDN}".to_owned(),
        key if key.starts_with('f')
            && key.len() >= 2
            && key[1..].chars().all(|c| c.is_ascii_digit()) =>
        {
            format!("{{{}}}", key.to_ascii_uppercase())
        }
        key if key.chars().count() == 1 => {
            let ch = key.chars().next().unwrap_or_default();
            if matches!(
                ch,
                '+' | '^' | '%' | '~' | '(' | ')' | '{' | '}' | '[' | ']'
            ) {
                format!("{{{ch}}}")
            } else {
                ch.to_string()
            }
        }
        other => return Err(format!("unknown key: {other}")),
    };
    let mut prefix = String::new();
    if chord.modifiers.control {
        prefix.push('^');
    }
    if chord.modifiers.alt {
        prefix.push('%');
    }
    if chord.modifiers.shift && chord.key.chars().count() == 1 {
        prefix.push('+');
    } else if chord.modifiers.shift {
        // Shift is expressed by wrapping named keys in `+`.
        return Ok(format!("{prefix}+{key}"));
    }
    Ok(format!("{prefix}{key}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chord_parse_normalises_modifiers_and_order() {
        let chord = KeyChord::parse("Shift+Cmd+T").unwrap();
        assert_eq!(chord.canonical(), "cmd+shift+t");
        assert!(KeyChord::parse("nope+nope").is_err());
        assert!(KeyChord::parse("").is_err());
    }

    #[test]
    fn blocked_combos_name_the_effect() {
        let mac = KeyChord::parse("cmd+shift+q").unwrap();
        assert!(blocked_shortcut(TargetOs::MacOs, &mac).is_some());
        let swapped = KeyChord::parse("ctrl+cmd+q").unwrap();
        assert!(blocked_shortcut(TargetOs::MacOs, &swapped).is_some());
        let win = KeyChord::parse("win+l").unwrap();
        assert!(blocked_shortcut(TargetOs::Windows, &win).is_some());
        let linux = KeyChord::parse("ctrl+alt+l").unwrap();
        assert!(blocked_shortcut(TargetOs::Linux, &linux).is_some());
        let safe = KeyChord::parse("cmd+c").unwrap();
        assert!(blocked_shortcut(TargetOs::MacOs, &safe).is_none());
    }

    #[test]
    fn sendkeys_translates_chords() {
        assert_eq!(
            sendkeys_chord(&KeyChord::parse("ctrl+shift+t").unwrap()).unwrap(),
            "^+t"
        );
        assert_eq!(
            sendkeys_chord(&KeyChord::parse("alt+f4").unwrap()).unwrap(),
            "%{F4}"
        );
        assert_eq!(
            sendkeys_chord(&KeyChord::parse("enter").unwrap()).unwrap(),
            "{ENTER}"
        );
    }
}
