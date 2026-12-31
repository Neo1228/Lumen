//! Preferences the session store has no slot for: language, per-event notifications, the default
//! indentation and the terminal shell. They live in `preferences.json` beside the session store so
//! the store's byte-for-byte schema stays as it is.

use crate::persist::SharedSettings;
use std::path::Path;
use std::sync::atomic::Ordering;

use lumen_terminal::daemon::Program;
use lumen_terminal::terminal::{TerminalConfig, TerminalPalette, TerminalSession};
use serde::{Deserialize, Serialize};

use super::SettingsField;
use super::window_chrome::MenuBarMode;
use crate::State;
use crate::status::StatusMessage;
pub use lumen_core::prefs::{EditorEndOfLine, EditorLigatures, TerminalFontFamily};
use lumen_i18n::Arg;
pub use lumen_platform::NotifySound;

mod model;
mod shared;
mod state_setters;
mod store;
mod types;
pub use model::Prefs;
pub use types::{
    AUTO_SAVE_DELAY_DEFAULT, AUTO_SAVE_DELAY_MAX, AUTO_SAVE_DELAY_MIN, AUTO_SAVE_DELAY_STEP,
    Density, DiffDefaultView, EDITOR_FONT_DEFAULT, EDITOR_FONT_MAX, EDITOR_FONT_MIN,
    EDITOR_LINE_HEIGHT_MAX, EDITOR_LINE_HEIGHT_MIN, EDITOR_WEIGHT_DEFAULT, EDITOR_WEIGHT_MAX,
    EDITOR_WEIGHT_MIN, Lang, MarkdownDefaultView, NotifyEvent, ReduceMotion, TERMINAL_FONT_DEFAULT,
    TERMINAL_FONT_MAX, TERMINAL_FONT_MIN, TERMINAL_LINE_HEIGHT_DEFAULT, TERMINAL_LINE_HEIGHT_MAX,
    TERMINAL_LINE_HEIGHT_MIN, TERMINAL_SCROLLBACK_CHOICES,
};
use types::{
    EDITOR_FONT_STEP, LIGATURE_FAMILIES, TERMINAL_FONT_STEP, TERMINAL_LINE_HEIGHT_STEP,
    TERMINAL_SCROLLBACK_MAX, TERMINAL_SCROLLBACK_MIN,
};

/// Environment that keeps a shell's history in a file of its own per workspace (bash and zsh use
/// `HISTFILE`, fish a named session). Empty when the history folder cannot be created.
fn workspace_history_env(data_dir: &Path, cwd: &Path) -> Vec<(String, String)> {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in cwd.as_os_str().as_encoded_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    let name: String = cwd
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect();
    let slug = format!("{name}-{hash:016x}");
    let dir = data_dir.join("shell-history");
    if std::fs::create_dir_all(&dir).is_err() {
        return Vec::new();
    }
    vec![
        (
            "HISTFILE".to_owned(),
            dir.join(format!("{slug}.history"))
                .to_string_lossy()
                .into_owned(),
        ),
        ("fish_history".to_owned(), format!("lumen_{slug}")),
    ]
}

#[cfg(test)]
mod tests {
    use super::store::FILE;
    use super::*;

    fn fresh(name: &str) -> (lumen_common::testutil::TestDir, State) {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-prefs", name);
        let state = State::new_with_data_dir(dir.to_path_buf());
        (dir, state)
    }

    #[test]
    fn preferences_default_and_round_trip() {
        let (dir, mut state) = fresh("roundtrip");
        let prefs = state.settings_ui().prefs().clone();
        assert_eq!(prefs.density, Density::Comfortable);
        assert_eq!(prefs.editor_font_size(), 13.0);
        assert_eq!(prefs.terminal_font_size(), 13.0);
        assert!(prefs.word_wrap());
        assert_eq!(prefs.terminal_scrollback(), 5_000);
        assert!(prefs.notify_sound);

        state.set_density(Density::Compact);
        state.set_editor_font_size(15.5);
        state.set_terminal_font_size(15.0);
        state.set_word_wrap(false);
        state.set_terminal_scrollback(20_000);
        drop(state);
        let loaded = Prefs::load(&dir);
        assert_eq!(loaded.density, Density::Compact);
        assert_eq!(loaded.editor_font_size, 15.5);
        assert_eq!(loaded.terminal_font_size, 15.0);
        assert!(!loaded.word_wrap);
        assert_eq!(loaded.terminal_scrollback, 20_000);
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
        assert_eq!(
            state.settings_ui().prefs().terminal_scrollback(),
            TERMINAL_SCROLLBACK_MIN
        );
        assert!(state.settings_ui().prefs().word_wrap());
        state.set_word_wrap(false);
        assert!(!state.settings_ui().prefs().word_wrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_bad_field_keeps_the_other_preferences() {
        let (dir, _state) = fresh("tolerant");
        std::fs::write(
            dir.join(FILE),
            r#"{"density":"compact","terminal_font_size":"huge","word_wrap":false,"unknown":1}"#,
        )
        .expect("write prefs");
        let loaded = Prefs::load(&dir);
        assert_eq!(loaded.density, Density::Compact);
        assert!(!loaded.word_wrap);
        assert_eq!(loaded.terminal_font_size, TERMINAL_FONT_DEFAULT);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
