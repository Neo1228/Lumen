//! Preferences the session store has no slot for: language, per-event notifications, the default
//! indentation and the terminal shell. They live in `preferences.json` beside the session store so
//! the store's byte-for-byte schema stays as it is.

use std::path::Path;

use lumen_terminal::terminal::TerminalSession;
use serde::{Deserialize, Serialize};

use crate::State;
use crate::status::StatusMessage;

const FILE: &str = lumen_core::paths::PREFERENCES_FILE;
/// Larger than any real preferences file; anything bigger is treated as damaged.
const MAX_BYTES: u64 = 64 * 1024;
/// Text size defaults and bounds, in pixels.
pub const EDITOR_FONT_DEFAULT: f32 = 13.0;
pub const EDITOR_FONT_MIN: f32 = 9.0;
pub const EDITOR_FONT_MAX: f32 = 24.0;
const EDITOR_FONT_STEP: f32 = 1.0;
pub const TERMINAL_FONT_DEFAULT: f32 = 12.5;
pub const TERMINAL_FONT_MIN: f32 = 9.0;
pub const TERMINAL_FONT_MAX: f32 = 24.0;
const TERMINAL_FONT_STEP: f32 = 0.5;
/// Scrollback choices offered in Settings, and the hard clamp for a stored value.
pub const TERMINAL_SCROLLBACK_CHOICES: [u32; 3] = [2_000, 10_000, 50_000];
const TERMINAL_SCROLLBACK_MIN: u32 = 100;
const TERMINAL_SCROLLBACK_MAX: u32 = 200_000;

/// Interface language of the Settings page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    En,
    Ko,
}

impl Lang {
    pub const ALL: [Self; 2] = [Self::En, Self::Ko];

    /// The language written in itself, as shown in the language switch.
    pub const fn native_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Ko => "한국어",
        }
    }
}

/// Vertical density of the Settings page and compact chrome.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
}

impl Density {
    pub const ALL: [Self; 2] = [Self::Comfortable, Self::Compact];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Comfortable => "Comfortable",
            Self::Compact => "Compact",
        }
    }
}

/// An event a desktop notification can be raised for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotifyEvent {
    TurnComplete,
    AgentComplete,
}

impl NotifyEvent {
    pub const ALL: [Self; 2] = [Self::TurnComplete, Self::AgentComplete];

    /// The `kind` string the inbox stores for the event.
    pub const fn kind(self) -> &'static str {
        match self {
            Self::TurnComplete => "turn",
            Self::AgentComplete => "agent",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub lang: Lang,
    pub notify_turn: bool,
    pub notify_agent: bool,
    /// Indent width for files that show none (2, 4 or 8); 0 keeps each language's own default.
    pub indent_width: u8,
    /// Shell the terminal starts instead of the account's; empty means the account's shell.
    pub terminal_shell: String,
    /// Vertical density of the Settings page.
    pub density: Density,
    /// Editor and viewer text size in pixels.
    pub editor_font_size: f32,
    /// Terminal grid text size in pixels.
    pub terminal_font_size: f32,
    /// Wrap long lines in the file viewer and editor; off scrolls sideways instead.
    pub word_wrap: bool,
    /// History rows the terminal keeps (at the session's width).
    pub terminal_scrollback: u32,
    /// Copy a terminal mouse selection to the clipboard as soon as it is released.
    pub terminal_copy_on_select: bool,
    /// Play a system sound with desktop notifications (macOS).
    pub notify_sound: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            lang: Lang::En,
            notify_turn: true,
            notify_agent: true,
            indent_width: 0,
            terminal_shell: String::new(),
            density: Density::Comfortable,
            editor_font_size: EDITOR_FONT_DEFAULT,
            terminal_font_size: TERMINAL_FONT_DEFAULT,
            word_wrap: true,
            terminal_scrollback: 10_000,
            terminal_copy_on_select: false,
            notify_sound: true,
        }
    }
}

impl Prefs {
    /// Read the file in `dir`; a missing or damaged file gives the defaults (a damaged one is kept
    /// aside so the user's text is not lost to the next save).
    pub(super) fn load(dir: &Path) -> Self {
        let path = dir.join(FILE);
        match crate::persist::read_capped_at(&path, MAX_BYTES) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| {
                lumen_core::fsutil::preserve_corrupt(&path);
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub(super) fn save(&self, dir: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|err| err.to_string())?;
        std::fs::create_dir_all(dir).map_err(|err| err.to_string())?;
        lumen_core::fsutil::write_atomic(&dir.join(FILE), text).map_err(|err| err.to_string())
    }

    #[must_use]
    pub fn notifies(&self, event: NotifyEvent) -> bool {
        match event {
            NotifyEvent::TurnComplete => self.notify_turn,
            NotifyEvent::AgentComplete => self.notify_agent,
        }
    }

    #[must_use]
    pub fn editor_font_size(&self) -> f32 {
        self.editor_font_size
            .clamp(EDITOR_FONT_MIN, EDITOR_FONT_MAX)
    }

    #[must_use]
    pub fn terminal_font_size(&self) -> f32 {
        self.terminal_font_size
            .clamp(TERMINAL_FONT_MIN, TERMINAL_FONT_MAX)
    }

    #[must_use]
    pub fn word_wrap(&self) -> bool {
        self.word_wrap
    }

    #[must_use]
    pub fn terminal_scrollback(&self) -> u32 {
        self.terminal_scrollback
            .clamp(TERMINAL_SCROLLBACK_MIN, TERMINAL_SCROLLBACK_MAX)
    }

    pub fn terminal_copy_on_select(&self) -> bool {
        self.terminal_copy_on_select
    }

    /// Whether a notification of inbox `kind` is wanted (kinds without a toggle always are).
    #[must_use]
    pub(crate) fn notifies_kind(&self, kind: &str) -> bool {
        NotifyEvent::ALL
            .iter()
            .find(|event| event.kind() == kind)
            .is_none_or(|event| self.notifies(*event))
    }
}

impl State {
    fn save_prefs(&mut self) {
        if let Err(err) = self.settings_ui.prefs.save(&self.data_dir) {
            self.status = StatusMessage::error(format!("Could not save preferences: {err}"));
        }
    }

    pub fn set_density(&mut self, density: Density) {
        self.settings_ui.prefs.density = density;
        self.save_prefs();
        self.status = StatusMessage::info(format!("Density: {}", density.label()));
    }

    pub fn set_editor_font_size(&mut self, size: f32) {
        let size = (size.clamp(EDITOR_FONT_MIN, EDITOR_FONT_MAX) * 2.0).round() / 2.0;
        self.settings_ui.prefs.editor_font_size = size;
        // Row wrap depends on the text width, so the cached row index and marks are rebuilt.
        self.tools.metrics = std::cell::RefCell::new(crate::editor::EditorMetrics::default());
        self.save_prefs();
        self.status = StatusMessage::info(format!("Editor font size: {size} px"));
    }

    pub fn step_editor_font_size(&mut self, delta: f32) {
        self.set_editor_font_size(
            self.settings_ui.prefs.editor_font_size() + delta * EDITOR_FONT_STEP,
        );
    }

    pub fn set_terminal_font_size(&mut self, size: f32) {
        let size = (size.clamp(TERMINAL_FONT_MIN, TERMINAL_FONT_MAX) * 2.0).round() / 2.0;
        self.settings_ui.prefs.terminal_font_size = size;
        self.save_prefs();
        self.status = StatusMessage::info(format!("Terminal font size: {size} px"));
    }

    pub fn step_terminal_font_size(&mut self, delta: f32) {
        self.set_terminal_font_size(
            self.settings_ui.prefs.terminal_font_size() + delta * TERMINAL_FONT_STEP,
        );
    }

    pub fn set_word_wrap(&mut self, on: bool) {
        self.settings_ui.prefs.word_wrap = on;
        self.tools.metrics = std::cell::RefCell::new(crate::editor::EditorMetrics::default());
        self.save_prefs();
        self.status = StatusMessage::info(if on { "Word wrap on" } else { "Word wrap off" });
    }

    pub fn set_terminal_scrollback(&mut self, rows: u32) {
        let rows = rows.clamp(TERMINAL_SCROLLBACK_MIN, TERMINAL_SCROLLBACK_MAX);
        self.settings_ui.prefs.terminal_scrollback = rows;
        self.save_prefs();
        self.status = StatusMessage::info(format!("Terminal scrollback: {rows} rows"));
    }

    pub fn set_terminal_copy_on_select(&mut self, on: bool) {
        self.settings_ui.prefs.terminal_copy_on_select = on;
        self.save_prefs();
        self.status = StatusMessage::info(if on {
            "Terminal copy on select on"
        } else {
            "Terminal copy on select off"
        });
    }

    pub fn set_notify_sound(&mut self, on: bool) {
        self.settings_ui.prefs.notify_sound = on;
        self.save_prefs();
        self.status = StatusMessage::info(if on {
            "Notification sounds on"
        } else {
            "Notification sounds off"
        });
    }

    /// Play the system notification sound off the UI thread when sounds are enabled (macOS
    /// `afplay`; other systems have no sound). `quiet` suppresses it for tests.
    pub(crate) fn play_notification_sound(&self, quiet: bool) {
        #[cfg(target_os = "macos")]
        {
            if quiet || !self.notifications || !self.settings_ui.prefs.notify_sound {
                return;
            }
            if self
                .muted_workspaces
                .contains(&self.cwd.to_string_lossy().into_owned())
            {
                return;
            }
            std::thread::spawn(|| {
                use std::process::{Command, Stdio};
                let _ = Command::new("afplay")
                    .arg("/System/Library/Sounds/Glass.aiff")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            });
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (quiet, self);
    }

    pub fn set_language(&mut self, lang: Lang) {
        self.settings_ui.prefs.lang = lang;
        self.save_prefs();
    }

    pub fn set_notify_event(&mut self, event: NotifyEvent, on: bool) {
        match event {
            NotifyEvent::TurnComplete => self.settings_ui.prefs.notify_turn = on,
            NotifyEvent::AgentComplete => self.settings_ui.prefs.notify_agent = on,
        }
        self.save_prefs();
    }

    pub fn set_notify_turn(&mut self, on: bool) {
        self.set_notify_event(NotifyEvent::TurnComplete, on);
    }

    pub fn set_notify_agent(&mut self, on: bool) {
        self.set_notify_event(NotifyEvent::AgentComplete, on);
    }

    /// Default indent width for files that show none: 0 (language default), 2, 4 or 8.
    pub fn set_indent_width(&mut self, width: u8) {
        if !matches!(width, 0 | 2 | 4 | 8) {
            return;
        }
        self.settings_ui.prefs.indent_width = width;
        self.save_prefs();
        self.status = StatusMessage::info(if width == 0 {
            "Default indent: by language".to_owned()
        } else {
            format!("Default indent: {width} spaces (applies to files opened next)")
        });
    }

    /// Set the terminal shell; blank restores the account's shell. A path that is not a file is
    /// refused so the next terminal never fails to start.
    pub fn set_terminal_shell(&mut self, shell: &str) {
        let shell = shell.trim();
        if !shell.is_empty() && !Path::new(shell).is_file() {
            self.status = StatusMessage::error(format!("Shell not found: {shell}"));
            return;
        }
        self.settings_ui.prefs.terminal_shell = shell.to_owned();
        self.save_prefs();
        self.status = StatusMessage::info(if shell.is_empty() {
            "Terminal shell: account default (applies to the next terminal)".to_owned()
        } else {
            format!("Terminal shell: {shell} (applies to the next terminal)")
        });
    }

    /// Start a terminal session in the workspace with the preferred shell (the account's when
    /// none is set).
    pub(crate) fn spawn_configured_shell(
        &self,
        rows: u16,
        cols: u16,
    ) -> Result<TerminalSession, String> {
        let custom = self.settings_ui.prefs.terminal_shell.trim();
        if custom.is_empty() {
            return TerminalSession::spawn_shell(&self.cwd, rows, cols);
        }
        let args: &[&str] = if cfg!(target_os = "macos") {
            &["-l"]
        } else {
            &[]
        };
        TerminalSession::spawn_with_args(&self.cwd, custom, args, rows, cols)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh(name: &str) -> (std::path::PathBuf, State) {
        let dir = std::env::temp_dir().join(format!(
            "lumen-prefs-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let state = State::new_with_data_dir(dir.clone());
        (dir, state)
    }

    #[test]
    fn preferences_default_and_round_trip() {
        let (dir, mut state) = fresh("roundtrip");
        let prefs = state.settings_ui().prefs().clone();
        assert_eq!(prefs.density, Density::Comfortable);
        assert_eq!(prefs.editor_font_size(), 13.0);
        assert_eq!(prefs.terminal_font_size(), 12.5);
        assert!(prefs.word_wrap());
        assert_eq!(prefs.terminal_scrollback(), 10_000);
        assert!(prefs.notify_sound);

        state.set_density(Density::Compact);
        state.set_editor_font_size(15.5);
        state.set_terminal_font_size(14.0);
        state.set_word_wrap(false);
        state.set_terminal_scrollback(20_000);
        state.set_notify_sound(false);
        drop(state);
        let loaded = Prefs::load(&dir);
        assert_eq!(loaded.density, Density::Compact);
        assert_eq!(loaded.editor_font_size, 15.5);
        assert_eq!(loaded.terminal_font_size, 14.0);
        assert!(!loaded.word_wrap);
        assert_eq!(loaded.terminal_scrollback, 20_000);
        assert!(!loaded.notify_sound);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn text_sizes_and_scrollback_clamp_to_supported_bounds() {
        let (dir, mut state) = fresh("bounds");
        state.set_editor_font_size(100.0);
        assert_eq!(
            state.settings_ui().prefs().editor_font_size(),
            EDITOR_FONT_MAX
        );
        state.set_editor_font_size(0.0);
        assert_eq!(
            state.settings_ui().prefs().editor_font_size(),
            EDITOR_FONT_MIN
        );
        state.set_terminal_font_size(100.0);
        assert_eq!(
            state.settings_ui().prefs().terminal_font_size(),
            TERMINAL_FONT_MAX
        );
        state.set_terminal_scrollback(0);
        assert_eq!(state.settings_ui().prefs().terminal_scrollback(), 100);
        assert!(state.settings_ui().prefs().word_wrap());
        state.set_word_wrap(false);
        assert!(!state.settings_ui().prefs().word_wrap());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
