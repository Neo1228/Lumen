//! Custom colour themes and terminal colour-scheme import.
//!
//! Themes live as JSON files in `<data dir>/themes/*.json` and are re-read when the directory
//! changes. The file format maps semantic colour tokens to `#rrggbb` / `#rrggbbaa` strings and
//! may carry a `terminal` object (background, foreground and sixteen ANSI colours). Terminal
//! colour schemes in iTerm2 (.itermcolors), Alacritty (TOML or YAML), Ghostty and Kitty
//! configuration syntax are parsed by `lumen_terminal::scheme` and converted to that same format.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::State;
use crate::status::StatusMessage;
use lumen_terminal::scheme::{
    TerminalScheme, normalize_scheme_name, parse_hex_rgba, parse_terminal_scheme,
};
use lumen_terminal::terminal::TerminalPalette;

mod file;
mod state;
mod ui;
pub(crate) use file::theme_from_terminal_scheme;
use file::{MAX_IMPORT_BYTES, MAX_THEME_BYTES, parse_ansi, themes_dir};
pub use file::{TerminalSchemeColors, ThemeFile};
pub use ui::LoadedTheme;
pub(crate) use ui::ThemesUi;

#[cfg(test)]
mod tests {
    use super::file::{THEMES_DIR, normalize_hex};
    use super::*;

    fn temp(name: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::TestDir::with_prefix("lumen-theme", name)
    }

    #[test]
    fn hex_colours_parse_and_normalize() {
        assert_eq!(parse_hex_rgba("#f00"), Some((255, 0, 0, 255)));
        assert_eq!(parse_hex_rgba("#11223344"), Some((0x11, 0x22, 0x33, 0x44)));
        assert_eq!(normalize_hex(" #AbCdEf ").as_deref(), Some("#abcdef"));
        assert_eq!(normalize_hex("#12"), None);
        assert_eq!(normalize_hex("nope"), None);
    }

    #[test]
    fn theme_files_load_pick_and_reload() {
        let dir = temp("state");
        let themes = dir.join(THEMES_DIR);
        std::fs::create_dir_all(&themes).unwrap();
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        assert!(state.custom_themes().is_empty());

        let theme = ThemeFile {
            name: "Moss".to_owned(),
            version: None,
            dark: true,
            colors: BTreeMap::from([("background".to_owned(), "#102010".to_owned())]),
            terminal: None,
        };
        let path = themes.join("moss.json");
        std::fs::write(&path, serde_json::to_string_pretty(&theme).unwrap()).unwrap();
        state.poll_themes();
        assert_eq!(state.custom_themes().len(), 1);
        assert_eq!(state.custom_themes()[0].id, "moss");

        state.set_theme_id("moss");
        assert_eq!(state.active_theme().map(|t| t.name.as_str()), Some("Moss"));
        let reloaded = State::new_with_data_dir(dir.to_path_buf());
        assert_eq!(reloaded.settings_ui().prefs().theme_id.as_str(), "moss");

        // Editing the file reloads the new name on the next scan.
        let changed = ThemeFile {
            name: "Moss Light".to_owned(),
            version: None,
            dark: false,
            ..theme
        };
        std::fs::write(&path, serde_json::to_string_pretty(&changed).unwrap()).unwrap();
        state.poll_themes();
        assert_eq!(
            state.active_theme().map(|t| t.name.as_str()),
            Some("Moss Light")
        );

        // The empty id is the built-in theme.
        state.set_theme_id("");
        assert_eq!(state.settings_ui().prefs().theme_id, "");
    }
}
