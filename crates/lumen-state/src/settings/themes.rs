//! Custom colour themes and terminal colour-scheme import.
//!
//! Themes live as JSON files in `<data dir>/themes/*.json` and are re-read when the directory
//! changes. The file format maps semantic colour tokens to `#rrggbb` / `#rrggbbaa` strings and
//! may carry a `terminal` object (background, foreground and sixteen ANSI colours). Terminal
//! colour schemes in iTerm2 (.itermcolors), Alacritty (TOML or YAML), Ghostty and Kitty
//! configuration syntax are converted to that same theme format by the small parsers below.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::State;
use crate::status::StatusMessage;
use lumen_terminal::terminal::TerminalPalette;

/// Directory in the data dir holding custom theme files.
pub(crate) const THEMES_DIR: &str = "themes";
/// Larger than any real theme file; anything bigger is skipped.
const MAX_THEME_BYTES: u64 = 64 * 1024;
/// Largest colour-scheme file accepted for import.
const MAX_IMPORT_BYTES: u64 = 512 * 1024;

/// One custom theme file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThemeFile {
    pub name: String,
    #[serde(default = "default_dark")]
    pub dark: bool,
    #[serde(default)]
    pub colors: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<TerminalSchemeColors>,
}

fn default_dark() -> bool {
    true
}

/// Terminal colours carried by a theme or produced by a scheme import.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TerminalSchemeColors {
    pub background: String,
    pub foreground: String,
    /// Sixteen ANSI colours, index 0..15.
    #[serde(default)]
    pub ansi: Vec<String>,
}

/// A loaded theme and the file stem it lives under.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadedTheme {
    pub id: String,
    pub theme: ThemeFile,
}

/// Directory-scanned theme cache with the signature of the last scan.
#[derive(Debug, Default)]
pub(crate) struct ThemesUi {
    pub(crate) loaded: Vec<LoadedTheme>,
    signature: Option<u64>,
}

fn themes_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(THEMES_DIR)
}

/// Parse `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa` (the leading `#` is optional) into RGBA.
pub fn parse_hex_rgba(text: &str) -> Option<(u8, u8, u8, u8)> {
    let trimmed = text.trim();
    let hex = trimmed
        .strip_prefix('#')
        .or_else(|| trimmed.strip_prefix("0x"))
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    if !(hex.len() == 3 || hex.len() == 4 || hex.len() == 6 || hex.len() == 8)
        || !hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    let digit = |at: usize| u8::from_str_radix(&hex[at..at + 1], 16).ok();
    let pair = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    match hex.len() {
        3 | 4 => {
            let (r, g, b) = (digit(0)?, digit(1)?, digit(2)?);
            let a = if hex.len() == 4 { digit(3)? } else { 0xf };
            Some((r * 17, g * 17, b * 17, a * 17))
        }
        _ => {
            let (r, g, b) = (pair(0)?, pair(2)?, pair(4)?);
            let a = if hex.len() == 8 { pair(6)? } else { 0xff };
            Some((r, g, b, a))
        }
    }
}

/// Normalize a colour to `#rrggbb` or `#rrggbbaa`.
pub(crate) fn normalize_hex(text: &str) -> Option<String> {
    let (r, g, b, a) = parse_hex_rgba(text)?;
    Some(if a == 0xff {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
    })
}

fn hex(rgb: (u8, u8, u8)) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb.0, rgb.1, rgb.2)
}

fn mix_rgb(a: (u8, u8, u8), b: (u8, u8, u8), percent: f32) -> (u8, u8, u8) {
    let p = percent.clamp(0.0, 100.0);
    let ch = |x: u8, y: u8| {
        (x as f32 * p / 100.0 + y as f32 * (100.0 - p) / 100.0)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    (ch(a.0, b.0), ch(a.1, b.1), ch(a.2, b.2))
}

fn luminance(rgb: (u8, u8, u8)) -> f32 {
    fn channel(v: u8) -> f32 {
        let c = f32::from(v) / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(rgb.0) + 0.7152 * channel(rgb.1) + 0.0722 * channel(rgb.2)
}

impl ThemeFile {
    /// Parse and validate a theme file.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut theme: Self = serde_json::from_str(text).map_err(|err| err.to_string())?;
        if theme.name.trim().is_empty() {
            return Err(crate::i18n::tr("korean.msg.theme_needs_a_name"));
        }
        theme.name = theme.name.trim().to_owned();
        for (key, value) in &mut theme.colors {
            let Some(normalized) = normalize_hex(value) else {
                return Err(crate::i18n::tr_with(
                    "korean.msg.invalid_colour_for",
                    &[("key", &key), ("value", &value)],
                ));
            };
            *value = normalized;
        }
        if let Some(terminal) = &mut theme.terminal {
            let Some(bg) = normalize_hex(&terminal.background) else {
                return Err(crate::i18n::tr("korean.msg.invalid_terminal_background"));
            };
            let Some(fg) = normalize_hex(&terminal.foreground) else {
                return Err(crate::i18n::tr("korean.msg.invalid_terminal_foreground"));
            };
            terminal.background = bg;
            terminal.foreground = fg;
            if !terminal.ansi.is_empty() && terminal.ansi.len() != 16 {
                return Err(crate::i18n::tr("korean.msg.terminal_ansi_needs_16_colours"));
            }
            for (index, value) in terminal.ansi.iter_mut().enumerate() {
                let Some(normalized) = normalize_hex(value) else {
                    return Err(crate::i18n::tr_with(
                        "korean.msg.invalid_terminal_ansi_colour",
                        &[("index", &index), ("value", &value)],
                    ));
                };
                *value = normalized;
            }
        }
        Ok(theme)
    }

    /// Stable file stem for this theme name.
    pub fn id_hint(&self) -> String {
        slug(&self.name)
    }
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            if dash && !out.is_empty() {
                out.push('-');
            }
            out.push(ch.to_ascii_lowercase());
            dash = false;
        } else {
            dash = true;
        }
    }
    if out.is_empty() {
        "theme".to_owned()
    } else {
        out
    }
}

impl ThemesUi {
    fn signature(dir: &Path) -> u64 {
        let mut entries: Vec<(String, u64, u128)> = Vec::new();
        if let Ok(read) = std::fs::read_dir(dir) {
            for entry in read.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.ends_with(".json") {
                    continue;
                }
                let meta = entry.metadata().ok();
                let len = meta.as_ref().map_or(0, |m| m.len());
                let modified = meta
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_nanos());
                entries.push((name, len, modified));
            }
        }
        entries.sort();
        // FNV-1a over the directory listing.
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for (name, len, modified) in entries {
            for byte in name.bytes() {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
            hash = (hash ^ len).wrapping_mul(0x0100_0000_01b3);
            hash = (hash ^ modified as u64).wrapping_mul(0x0100_0000_01b3);
        }
        hash
    }

    fn read_dir(dir: &Path) -> Vec<LoadedTheme> {
        let mut loaded = Vec::new();
        let Ok(read) = std::fs::read_dir(dir) else {
            return loaded;
        };
        for entry in read.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let Some(id) = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .map(str::to_owned)
            else {
                continue;
            };
            let Ok(text) = crate::persist::read_capped_at(&path, MAX_THEME_BYTES) else {
                continue;
            };
            if let Ok(theme) = ThemeFile::parse(&text) {
                loaded.push(LoadedTheme { id, theme });
            }
        }
        loaded.sort_by(|a, b| {
            a.theme
                .name
                .to_lowercase()
                .cmp(&b.theme.name.to_lowercase())
        });
        loaded
    }

    pub(crate) fn load(data_dir: &Path) -> Self {
        let dir = themes_dir(data_dir);
        let signature = Self::signature(&dir);
        Self {
            loaded: Self::read_dir(&dir),
            signature: Some(signature),
        }
    }

    /// Re-read the directory if its listing changed. True when the loaded themes changed.
    pub(crate) fn refresh(&mut self, data_dir: &Path) -> bool {
        let dir = themes_dir(data_dir);
        let signature = Self::signature(&dir);
        if self.signature == Some(signature) {
            return false;
        }
        self.signature = Some(signature);
        let loaded = Self::read_dir(&dir);
        let changed = loaded != self.loaded;
        self.loaded = loaded;
        changed
    }
}

impl State {
    /// All loaded custom themes, sorted by display name.
    #[must_use]
    pub fn custom_themes(&self) -> &[LoadedTheme] {
        &self.settings_ui.themes.loaded
    }

    /// The active custom theme, when one is selected and still on disk.
    #[must_use]
    pub fn active_theme(&self) -> Option<&ThemeFile> {
        let pane = self.pane_prefs();
        let slots_custom =
            pane.theme_light_slot != "built-in" || pane.theme_dark_slot != "built-in";
        let id = if slots_custom {
            let slot = if self.base_theme_dark() {
                &pane.theme_dark_slot
            } else {
                &pane.theme_light_slot
            };
            if slot == "built-in" {
                return None;
            }
            slot
        } else {
            &self.settings_ui.prefs.theme_id
        };
        if id.is_empty() {
            return None;
        }
        self.settings_ui
            .themes
            .loaded
            .iter()
            .find(|loaded| &loaded.id == id)
            .map(|loaded| &loaded.theme)
    }

    /// Options for one appearance slot: Built-in followed by matching custom themes.
    pub fn theme_slot_choices(&self, dark: bool) -> Vec<(String, bool)> {
        let pane = self.pane_prefs();
        let current = if dark {
            &pane.theme_dark_slot
        } else {
            &pane.theme_light_slot
        };
        let mut out = vec![(
            crate::i18n::tr("settings_a.appearance.builtin").to_owned(),
            current == "built-in",
        )];
        out.extend(
            self.settings_ui
                .themes
                .loaded
                .iter()
                .filter(|loaded| loaded.theme.dark == dark)
                .map(|loaded| (loaded.theme.name.clone(), loaded.id == *current)),
        );
        out
    }

    pub(crate) fn theme_slot_id(&self, dark: bool, index: u8) -> String {
        if index == 0 {
            return "built-in".to_owned();
        }
        self.settings_ui
            .themes
            .loaded
            .iter()
            .filter(|loaded| loaded.theme.dark == dark)
            .nth(usize::from(index - 1))
            .map_or_else(|| "built-in".to_owned(), |loaded| loaded.id.clone())
    }

    /// Whether the visible theme is dark: the active custom theme's own flag, else the store's.
    #[must_use]
    pub fn theme_is_dark(&self) -> bool {
        self.active_theme()
            .map_or_else(|| self.base_theme_dark(), |theme| theme.dark)
    }

    /// The built-in palette's darkness: the OS appearance in System mode, else the stored choice.
    #[must_use]
    pub fn base_theme_dark(&self) -> bool {
        if self.settings_ui.prefs.follow_system_theme {
            self.settings_ui
                .os_dark
                .load(std::sync::atomic::Ordering::Relaxed)
        } else {
            self.theme_dark
        }
    }

    /// Display name of the active colour theme (the custom name or the built-in label).
    #[must_use]
    pub fn active_theme_label(&self) -> String {
        self.active_theme().map_or_else(
            || {
                if self.base_theme_dark() {
                    "Dark".to_owned()
                } else {
                    "Light".to_owned()
                }
            },
            |theme| theme.name.clone(),
        )
    }

    /// Re-scan the themes directory; true when the loaded themes changed.
    pub(crate) fn poll_themes(&mut self) -> bool {
        let os_dark = self
            .settings_ui
            .os_dark
            .load(std::sync::atomic::Ordering::Relaxed);
        let os_changed = self.settings_ui.prefs.follow_system_theme
            && self.settings_ui.os_dark_seen.replace(os_dark) != os_dark;
        if self.settings_ui.themes.refresh(&self.data_dir) || os_changed {
            self.mark_dirty();
            true
        } else {
            false
        }
    }

    /// Select a custom theme by file id (empty returns to the built-in theme).
    pub fn set_theme_id(&mut self, id: &str) {
        let id = id.trim();
        if !id.is_empty()
            && !self
                .settings_ui
                .themes
                .loaded
                .iter()
                .any(|loaded| loaded.id == id)
        {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.theme_not_found_id",
                &[("id", crate::i18n::Arg::Str(&crate::i18n::display_arg(&id)))],
            ));
            return;
        }
        self.settings_ui.prefs.theme_id = id.to_owned();
        if let Some(theme) = self.active_theme() {
            self.theme_dark = theme.dark;
            self.save();
        }
        let message = crate::i18n::tr_args(
            "state.msg.theme_name",
            &[(
                "name",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(self.active_theme_label()))),
            )],
        );
        if let Err(err) = self.settings_ui.prefs.save(&self.data_dir) {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.prefs.save_failed",
                &[(
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                )],
            ));
            return;
        }
        self.status = StatusMessage::info(message);
    }

    /// Every colour theme the picker offers: the built-in one first, then each custom theme from
    /// the themes folder. Each entry is its display name and whether it is the active one.
    #[must_use]
    pub fn colour_theme_choices(&self) -> Vec<(String, bool)> {
        let current = &self.settings_ui.prefs.theme_id;
        let builtin = if self.theme_dark { "Dark" } else { "Light" };
        let mut out = vec![(builtin.to_owned(), current.is_empty())];
        out.extend(
            self.settings_ui
                .themes
                .loaded
                .iter()
                .map(|loaded| (loaded.theme.name.clone(), loaded.id == *current)),
        );
        out
    }

    /// Select the colour theme at `index` of [`Self::colour_theme_choices`].
    pub fn set_colour_theme_index(&mut self, index: usize) {
        let id = match index.checked_sub(1) {
            None => String::new(),
            Some(at) => match self.settings_ui.themes.loaded.get(at) {
                Some(loaded) => loaded.id.clone(),
                None => return,
            },
        };
        self.set_theme_id(&id);
    }

    /// Cycle the built-in theme and the custom themes. `delta` is `1` or `-1`.
    pub fn step_colour_theme(&mut self, delta: i32) {
        let mut ids: Vec<String> = vec![String::new()];
        ids.extend(
            self.settings_ui
                .themes
                .loaded
                .iter()
                .map(|loaded| loaded.id.clone()),
        );
        let current = self.settings_ui.prefs.theme_id.clone();
        let at = ids.iter().position(|id| *id == current).unwrap_or(0) as i32;
        let len = ids.len() as i32;
        let next = ((at + delta).rem_euclid(len)) as usize;
        let id = ids[next].clone();
        self.set_theme_id(&id);
    }

    /// Step through the built-in terminal palettes.
    pub fn cycle_terminal_palette(&mut self, delta: i32) {
        let current = self.settings_ui.prefs.terminal_palette();
        let all = TerminalPalette::ALL;
        let at = all.iter().position(|p| *p == current).unwrap_or(0) as i32;
        let next = ((at + delta).rem_euclid(all.len() as i32)) as usize;
        self.set_terminal_palette(all[next]);
    }

    /// The terminal colour scheme currently in effect: the active custom theme's terminal
    /// section when it has one, else the chosen built-in palette.
    #[must_use]
    pub fn terminal_colors(&self) -> lumen_terminal::terminal::TerminalColors {
        if let Some(scheme) = self.terminal_scheme() {
            return scheme.colors();
        }
        if self.settings_ui.prefs.terminal_follows_app_theme {
            let palette = if self.theme_is_dark() {
                TerminalPalette::Midnight
            } else {
                TerminalPalette::Paper
            };
            return palette.colors();
        }
        if let Some(terminal) = self
            .active_theme()
            .and_then(|theme| theme.terminal.as_ref())
            && let (Some(bg), Some(fg), Some(ansi)) = (
                parse_hex_rgba(&terminal.background),
                parse_hex_rgba(&terminal.foreground),
                parse_ansi(&terminal.ansi),
            )
        {
            return lumen_terminal::terminal::TerminalColors {
                foreground: (fg.0, fg.1, fg.2),
                background: (bg.0, bg.1, bg.2),
                ansi,
            };
        }
        self.settings_ui.prefs.terminal_palette().colors()
    }

    /// Import a theme or terminal colour scheme from `path`. iTerm2 `.itermcolors`, Alacritty
    /// TOML/YAML, Ghostty and Kitty colour files are converted to a theme JSON; a `.json` theme
    /// file is validated and copied. The imported theme is written under `<data dir>/themes/`
    /// and selected.
    pub fn import_color_scheme(&mut self, path: &str) -> bool {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            self.status =
                StatusMessage::error(crate::i18n::tr("state.msg.enter_a_colour_scheme_file_path"));
            return false;
        }
        let path = Path::new(trimmed);
        let text = match crate::persist::read_capped_at(path, MAX_IMPORT_BYTES) {
            Ok(text) => text,
            Err(_) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.could_not_read_trimmed_as_a_text_file",
                    &[(
                        "trimmed",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&trimmed)),
                    )],
                ));
                return false;
            }
        };
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("Imported");
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase);
        let is_json = extension.as_deref() == Some("json")
            || text.trim_start().starts_with('{') && extension.is_none();
        let theme = if is_json {
            match ThemeFile::parse(&text) {
                Ok(theme) => theme,
                Err(err) => {
                    self.status = StatusMessage::error(crate::i18n::tr_args(
                        "state.msg.invalid_theme_file_stem_err",
                        &[
                            (
                                "stem",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&stem)),
                            ),
                            (
                                "err",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                            ),
                        ],
                    ));
                    return false;
                }
            }
        } else {
            match parse_terminal_scheme(&text, Some(stem)) {
                Ok(scheme) => theme_from_terminal_scheme(stem, &scheme),
                Err(err) => {
                    self.status = StatusMessage::error(crate::i18n::tr_args(
                        "state.msg.could_not_import_stem_err",
                        &[
                            (
                                "stem",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&stem)),
                            ),
                            (
                                "err",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                            ),
                        ],
                    ));
                    return false;
                }
            }
        };
        let dir = themes_dir(&self.data_dir);
        if let Err(err) = std::fs::create_dir_all(&dir) {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.could_not_create_themes_folder_err",
                &[(
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                )],
            ));
            return false;
        }
        let id = theme.id_hint();
        let pretty = match serde_json::to_string_pretty(&theme) {
            Ok(text) => text,
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.could_not_write_theme_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
                return false;
            }
        };
        if let Err(err) = lumen_core::fsutil::write_atomic(&dir.join(format!("{id}.json")), pretty)
        {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.could_not_write_theme_err",
                &[(
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                )],
            ));
            return false;
        }
        self.settings_ui.themes = ThemesUi::load(&self.data_dir);
        self.set_theme_id(&id);
        self.status = StatusMessage::success(crate::i18n::tr_args(
            "state.msg.imported_theme_arg0",
            &[(
                "arg0",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(theme.name))),
            )],
        ));
        true
    }
    /// Import the Ghostty config at `~/.config/ghostty/config` as a custom theme.
    pub fn import_ghostty_config(&mut self) -> bool {
        let path = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(".config")
            .join("ghostty")
            .join("config");
        self.import_color_scheme(&path.to_string_lossy())
    }

    /// Import the Kitty config at `~/.config/kitty/kitty.conf` as a custom theme.
    pub fn import_kitty_config(&mut self) -> bool {
        let path = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(".config")
            .join("kitty")
            .join("kitty.conf");
        self.import_color_scheme(&path.to_string_lossy())
    }

    /// Install one of the bundled terminal schemes as a custom theme and make it active.
    pub fn install_bundled_scheme(&mut self, scheme_id: &str) -> bool {
        let Some(scheme) = lumen_terminal::terminal::theme_library::find(scheme_id) else {
            return false;
        };
        let parsed = TerminalScheme {
            name: scheme.label.to_owned(),
            foreground: scheme.foreground,
            background: scheme.background,
            ansi: scheme.ansi(),
        };
        let theme = theme_from_terminal_scheme(scheme.label, &parsed);
        let dir = themes_dir(&self.data_dir);
        if std::fs::create_dir_all(&dir).is_err() {
            return false;
        }
        let id = scheme.id.to_owned();
        let Ok(pretty) = serde_json::to_string_pretty(&theme) else {
            return false;
        };
        if lumen_core::fsutil::write_atomic(&dir.join(format!("{id}.json")), pretty).is_err() {
            return false;
        }
        self.settings_ui.themes = ThemesUi::load(&self.data_dir);
        self.set_theme_id(&id);
        true
    }

    /// The bundled terminal schemes for the Settings library list.
    #[must_use]
    pub fn bundled_terminal_schemes()
    -> &'static [lumen_terminal::terminal::theme_library::BundledScheme] {
        lumen_terminal::terminal::theme_library::schemes()
    }
}

fn parse_ansi(values: &[String]) -> Option<[(u8, u8, u8); 16]> {
    if values.len() != 16 {
        return None;
    }
    let mut out = [(0u8, 0u8, 0u8); 16];
    for (slot, value) in out.iter_mut().zip(values) {
        let (r, g, b, _) = parse_hex_rgba(value)?;
        *slot = (r, g, b);
    }
    Some(out)
}

/// Colours of one terminal colour scheme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalScheme {
    pub name: String,
    pub foreground: (u8, u8, u8),
    pub background: (u8, u8, u8),
    pub ansi: [(u8, u8, u8); 16],
}

impl TerminalScheme {
    fn complete(mut self) -> Result<Self, String> {
        if self.ansi.iter().all(|c| *c == (0, 0, 0)) {
            return Err(crate::i18n::tr(
                "korean.msg.colour_scheme_has_no_ansi_colours",
            ));
        }
        // A missing slot stays black; every real scheme defines (almost) all sixteen.
        if self.foreground == (0, 0, 0) {
            self.foreground = (0xdd, 0xdd, 0xdd);
        }
        Ok(self)
    }
}

/// Convert a parsed terminal scheme into the Lumen theme file format.
pub(crate) fn theme_from_terminal_scheme(file_name: &str, scheme: &TerminalScheme) -> ThemeFile {
    let (bg, fg, ansi) = (scheme.background, scheme.foreground, scheme.ansi);
    let mut colors = BTreeMap::new();
    let mut set = |key: &str, value: (u8, u8, u8)| {
        colors.insert(key.to_owned(), hex(value));
    };
    set("background", bg);
    set("foreground", fg);
    let card = mix_rgb(fg, bg, 7.0);
    let panel = mix_rgb(fg, bg, 4.0);
    set("card", card);
    set("popover", card);
    set("popover_foreground", fg);
    set("panel_surface", panel);
    set("sidebar", card);
    set("worktree_sidebar", card);
    set("worktree_sidebar_foreground", fg);
    set("chat_canvas", bg);
    set("chat_foreground", fg);
    set("chat_foreground_strong", fg);
    set("muted_foreground", mix_rgb(fg, bg, 65.0));
    set("secondary", mix_rgb(fg, bg, 12.0));
    set("secondary_foreground", fg);
    set("accent", mix_rgb(ansi[4], bg, 55.0));
    set("accent_foreground", fg);
    set("primary", fg);
    set("primary_foreground", bg);
    set("input", mix_rgb(fg, bg, 22.0));
    set("border", mix_rgb(fg, bg, 16.0));
    set("ring", ansi[4]);
    set("destructive", ansi[1]);
    set("success", ansi[2]);
    set("warning_text", ansi[3]);
    set("callout_note", ansi[4]);
    set("chat_unread", ansi[4]);
    set("code_keyword", ansi[4]);
    set("code_string", ansi[2]);
    set("code_number", ansi[3]);
    set("code_comment", ansi[8]);
    set("code_function", ansi[6]);
    set("terminal_background", bg);
    set("terminal_foreground", fg);
    ThemeFile {
        name: normalize_scheme_name(file_name),
        dark: luminance(bg) < 0.45,
        colors,
        terminal: Some(TerminalSchemeColors {
            background: hex(bg),
            foreground: hex(fg),
            ansi: ansi.iter().map(|c| hex(*c)).collect(),
        }),
    }
}

fn normalize_scheme_name(name: &str) -> String {
    let name = name.trim().trim_end_matches(".itermcolors");
    if name.is_empty() {
        "Imported".to_owned()
    } else {
        name.to_owned()
    }
}

/// Detect the scheme format from its text and file-name hint and parse it.
pub fn parse_terminal_scheme(text: &str, name: Option<&str>) -> Result<TerminalScheme, String> {
    let name = normalize_scheme_name(name.unwrap_or("Imported"));
    let lower_hint = name.to_ascii_lowercase();
    let trimmed = text.trim_start();
    if lower_hint.ends_with(".itermcolors")
        || trimmed.starts_with("<?xml")
        || trimmed.contains("<plist")
    {
        return parse_itermcolors(text, &name);
    }
    if trimmed.contains("[colors.primary]") || trimmed.contains("[colors.normal]") {
        return parse_alacritty_toml(text, &name);
    }
    if text
        .lines()
        .any(|line| line.trim_start().starts_with("terminal_colors:"))
    {
        return parse_warp_yaml(text, &name);
    }
    if looks_like_yaml(text) {
        return parse_alacritty_yaml(text, &name);
    }
    if text.lines().any(|line| {
        let t = line.trim();
        t.starts_with("palette") || t.starts_with("background =") || t.starts_with("foreground =")
    }) {
        return parse_ghostty_conf(text, &name);
    }
    if text
        .lines()
        .any(|line| line.trim_start().starts_with("color0 "))
    {
        return parse_kitty_conf(text, &name);
    }
    parse_conf(text, &name)
}

fn looks_like_yaml(text: &str) -> bool {
    text.lines().any(|line| line.trim_end() == "colors:")
        || text.lines().any(|line| line.trim() == "primary:")
        || text
            .lines()
            .any(|line| line.trim_start().starts_with("background:") && !line.contains('='))
}

fn parse_color_value(value: &str) -> Option<(u8, u8, u8)> {
    let value = value.trim().trim_matches(|ch| ch == '"' || ch == '\'');
    let token = value.split_whitespace().next().unwrap_or(value);
    let token = token.trim_matches(|ch| ch == '"' || ch == '\'');
    let (r, g, b, _) = parse_hex_rgba(token)?;
    Some((r, g, b))
}

/// Parse an iTerm2 `.itermcolors` XML plist with the small plist reader below.
pub fn parse_itermcolors(text: &str, name: &str) -> Result<TerminalScheme, String> {
    let root = PlistParser::new(text).parse()?;
    let dict = root
        .as_dict()
        .ok_or(crate::i18n::tr("korean.msg.expected_a_plist_dict"))?;
    let color = |key: &str| -> Option<(u8, u8, u8)> {
        let entry = dict.iter().find(|(k, _)| k == key)?;
        let fields = entry.1.as_dict()?;
        let component = |name: &str| -> f32 {
            fields
                .iter()
                .find(|(k, _)| k == name)
                .and_then(|(_, value)| value.as_f32())
                .unwrap_or(0.0)
                .clamp(0.0, 1.0)
        };
        Some((
            (component("Red Component") * 255.0).round() as u8,
            (component("Green Component") * 255.0).round() as u8,
            (component("Blue Component") * 255.0).round() as u8,
        ))
    };
    let mut ansi = [(0u8, 0u8, 0u8); 16];
    let mut found = 0;
    for (slot, cell) in ansi.iter_mut().enumerate() {
        if let Some(c) = color(&format!("Ansi {slot} Color")) {
            *cell = c;
            found += 1;
        }
    }
    if found == 0 {
        return Err(crate::i18n::tr("korean.msg.no_ansi_colour_entries_found"));
    }
    TerminalScheme {
        name: name.to_owned(),
        foreground: color("Foreground Color")
            .ok_or(crate::i18n::tr("korean.msg.missing_foreground_color"))?,
        background: color("Background Color")
            .ok_or(crate::i18n::tr("korean.msg.missing_background_color"))?,
        ansi,
    }
    .complete()
}

/// Minimal XML plist reader: enough for dictionaries, arrays, strings, numbers and booleans.
struct PlistParser<'a> {
    text: &'a str,
    at: usize,
}

#[derive(Clone, Debug, PartialEq)]
enum PlistValue {
    String(String),
    Real(f64),
    Int(i64),
    Bool(bool),
    Dict(Vec<(String, PlistValue)>),
    Array(Vec<PlistValue>),
    Other,
}

impl PlistValue {
    fn as_dict(&self) -> Option<&[(String, PlistValue)]> {
        match self {
            Self::Dict(entries) => Some(entries),
            _ => None,
        }
    }

    fn as_f32(&self) -> Option<f32> {
        match self {
            Self::Real(value) => Some(*value as f32),
            Self::Int(value) => Some(*value as f32),
            Self::String(value) => value.trim().parse().ok(),
            _ => None,
        }
    }
}

impl<'a> PlistParser<'a> {
    fn new(text: &'a str) -> Self {
        Self { text, at: 0 }
    }

    fn parse(mut self) -> Result<PlistValue, String> {
        self.skip_before("<plist")?;
        let start = self.text[self.at..]
            .find('>')
            .ok_or(crate::i18n::tr("korean.msg.unterminated_plist_tag"))?;
        self.at += start + 1;
        self.skip_ws_and_comments();
        let value = self.value()?;
        Ok(value)
    }

    fn skip_ws_and_comments(&mut self) {
        loop {
            let rest = &self.text[self.at..];
            let trimmed = rest.trim_start();
            self.at += rest.len() - trimmed.len();
            if self.text[self.at..].starts_with("<!--")
                && let Some(end) = self.text[self.at..].find("-->")
            {
                self.at += end + 3;
                continue;
            }
            break;
        }
    }

    fn skip_before(&mut self, needle: &str) -> Result<(), String> {
        let found = self
            .text
            .find(needle)
            .ok_or(crate::i18n::tr("korean.msg.not_a_plist_file"))?;
        self.at = found;
        Ok(())
    }

    fn tag(&mut self) -> Option<(String, bool)> {
        self.skip_ws_and_comments();
        let rest = &self.text[self.at..];
        if !rest.starts_with('<') {
            return None;
        }
        let end = rest.find('>')?;
        let raw = rest[1..end].trim();
        self.at += end + 1;
        if let Some(name) = raw.strip_prefix('/') {
            return Some((format!("/{}", name.trim()), true));
        }
        let closing = raw.ends_with('/');
        let name = raw.trim_end_matches('/').split_whitespace().next()?;
        Some((name.to_owned(), closing))
    }

    fn text_until_close(&mut self, tag: &str) -> Result<String, String> {
        let close = format!("</{tag}>");
        let rest = &self.text[self.at..];
        let end = rest
            .find(&close)
            .ok_or_else(|| format!("missing </{tag}>"))?;
        let raw = rest[..end].trim();
        self.at += end + close.len();
        // Unescape the few entities plist strings use.
        let text = raw
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&");
        Ok(text)
    }

    fn value(&mut self) -> Result<PlistValue, String> {
        let (tag, self_closing) = self
            .tag()
            .ok_or(crate::i18n::tr("korean.msg.expected_a_plist_value"))?;
        match tag.as_str() {
            "dict" => {
                let mut entries = Vec::new();
                if !self_closing {
                    loop {
                        self.skip_ws_and_comments();
                        if self.text[self.at..].starts_with("</dict>") {
                            self.at += "</dict>".len();
                            break;
                        }
                        let (key_tag, key_close) = self
                            .tag()
                            .ok_or(crate::i18n::tr("korean.msg.unterminated_dict"))?;
                        if key_tag == "/dict" {
                            break;
                        }
                        if key_tag != "key" {
                            return Err(format!("expected <key>, got <{key_tag}>"));
                        }
                        let key = if key_close {
                            String::new()
                        } else {
                            self.text_until_close("key")?
                        };
                        let value = self.value()?;
                        entries.push((key, value));
                    }
                }
                Ok(PlistValue::Dict(entries))
            }
            "array" => {
                let mut items = Vec::new();
                if !self_closing {
                    loop {
                        self.skip_ws_and_comments();
                        if self.text[self.at..].starts_with("</array>") {
                            self.at += "</array>".len();
                            break;
                        }
                        if self.text[self.at..].starts_with("</") {
                            let (name, _) = self
                                .tag()
                                .ok_or(crate::i18n::tr("korean.msg.unterminated_array"))?;
                            if name == "/array" {
                                break;
                            }
                            return Err(format!("unexpected </{name}> in array"));
                        }
                        items.push(self.value()?);
                    }
                }
                Ok(PlistValue::Array(items))
            }
            "string" => {
                if self_closing {
                    Ok(PlistValue::String(String::new()))
                } else {
                    Ok(PlistValue::String(self.text_until_close("string")?))
                }
            }
            "real" => {
                if self_closing {
                    return Ok(PlistValue::Real(0.0));
                }
                let text = self.text_until_close("real")?;
                text.trim()
                    .parse()
                    .map(PlistValue::Real)
                    .map_err(|_err| format!("invalid real: {text}"))
            }
            "integer" => {
                if self_closing {
                    return Ok(PlistValue::Int(0));
                }
                let text = self.text_until_close("integer")?;
                text.trim()
                    .parse()
                    .map(PlistValue::Int)
                    .map_err(|_err| format!("invalid integer: {text}"))
            }
            "true" => Ok(PlistValue::Bool(true)),
            "false" => Ok(PlistValue::Bool(false)),
            "data" | "date" => {
                if !self_closing {
                    let _ = self.text_until_close(&tag);
                }
                Ok(PlistValue::Other)
            }
            other => Err(format!("unexpected plist tag <{other}>")),
        }
    }
}

/// Parse an Alacritty TOML colour section (`[colors.primary]`, `[colors.normal]`, `[colors.bright]`).
pub fn parse_alacritty_toml(text: &str, name: &str) -> Result<TerminalScheme, String> {
    let mut section = String::new();
    let mut fg = None;
    let mut bg = None;
    let mut ansi = [(0u8, 0u8, 0u8); 16];
    let names = [
        ("black", 0usize),
        ("red", 1),
        ("green", 2),
        ("yellow", 3),
        ("blue", 4),
        ("magenta", 5),
        ("cyan", 6),
        ("white", 7),
    ];
    for raw_line in text.lines() {
        let line = strip_inline_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line
                .trim_matches(|c| c == '[' || c == ']')
                .trim()
                .to_owned();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let Some(color) = parse_color_value(value) else {
            continue;
        };
        match (section.as_str(), key) {
            ("colors.primary", "foreground") => fg = Some(color),
            ("colors.primary", "background") => bg = Some(color),
            ("colors.normal", _) | ("colors.bright", _) => {
                if let Some((_, slot)) = names.iter().find(|(n, _)| *n == key) {
                    let offset = if section == "colors.bright" { 8 } else { 0 };
                    ansi[slot + offset] = color;
                }
            }
            ("colors", "foreground") => fg = Some(color),
            ("colors", "background") => bg = Some(color),
            _ => {}
        }
    }
    TerminalScheme {
        name: name.to_owned(),
        foreground: fg.ok_or("missing colors.primary.foreground")?,
        background: bg.ok_or("missing colors.primary.background")?,
        ansi,
    }
    .complete()
}

/// Parse an Alacritty YAML colour section.
pub fn parse_alacritty_yaml(text: &str, name: &str) -> Result<TerminalScheme, String> {
    let mut section = String::new();
    let mut fg = None;
    let mut bg = None;
    let mut ansi = [(0u8, 0u8, 0u8); 16];
    let names = [
        ("black", 0usize),
        ("red", 1),
        ("green", 2),
        ("yellow", 3),
        ("blue", 4),
        ("magenta", 5),
        ("cyan", 6),
        ("white", 7),
    ];
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if value.is_empty() {
            // Section header; nested `colors:` is level 0, children level > 0.
            section = if key == "colors" {
                String::new()
            } else if indent > 0 {
                key.to_owned()
            } else {
                String::new()
            };
            continue;
        }
        let Some(color) = parse_color_value(value) else {
            continue;
        };
        match (section.as_str(), key) {
            ("primary", "foreground") => fg = Some(color),
            ("primary", "background") => bg = Some(color),
            ("normal", _) | ("bright", _) => {
                if let Some((_, slot)) = names.iter().find(|(n, _)| *n == key) {
                    let offset = if section == "bright" { 8 } else { 0 };
                    ansi[slot + offset] = color;
                }
            }
            _ => {}
        }
    }
    TerminalScheme {
        name: name.to_owned(),
        foreground: fg.ok_or("missing colors.primary.foreground")?,
        background: bg.ok_or("missing colors.primary.background")?,
        ansi,
    }
    .complete()
}

/// Parse a Warp theme YAML: top-level `background`/`foreground` plus `terminal_colors:`
/// with `normal:` and `bright:` swatch maps.
pub(super) fn parse_warp_yaml(text: &str, name: &str) -> Result<TerminalScheme, String> {
    let mut section = String::new();
    let mut fg = None;
    let mut bg = None;
    let mut ansi = [(0u8, 0u8, 0u8); 16];
    let names = [
        ("black", 0usize),
        ("red", 1),
        ("green", 2),
        ("yellow", 3),
        ("blue", 4),
        ("magenta", 5),
        ("cyan", 6),
        ("white", 7),
    ];
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if value.is_empty() {
            section = key.to_owned();
            continue;
        }
        let Some(color) = parse_color_value(value) else {
            continue;
        };
        match (section.as_str(), key) {
            (_, "background") => bg = Some(color),
            (_, "foreground") => fg = Some(color),
            ("normal", _) | ("bright", _) => {
                if let Some((_, slot)) = names.iter().find(|(n, _)| *n == key) {
                    let offset = if section == "bright" { 8 } else { 0 };
                    ansi[slot + offset] = color;
                }
            }
            _ => {}
        }
    }
    TerminalScheme {
        name: name.to_owned(),
        foreground: fg.ok_or("missing foreground")?,
        background: bg.ok_or("missing background")?,
        ansi,
    }
    .complete()
}

/// Parse a Ghostty colour config: `background = #...`, `foreground = #...`, `palette = N=#...`.
pub fn parse_ghostty_conf(text: &str, name: &str) -> Result<TerminalScheme, String> {
    let mut fg = None;
    let mut bg = None;
    let mut ansi = [(0u8, 0u8, 0u8); 16];
    for raw in text.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("palette") {
            let rest = rest.trim_start();
            let rest = rest.strip_prefix('=').unwrap_or(rest).trim();
            let Some((slot, color)) = rest.split_once('=') else {
                continue;
            };
            if let Ok(index) = slot.trim().parse::<usize>()
                && index < 16
                && let Some(color) = parse_color_value(color)
            {
                ansi[index] = color;
            }
            continue;
        }
        let Some((key, value)) = trimmed.split_once('=') else {
            continue;
        };
        let Some(color) = parse_color_value(value) else {
            continue;
        };
        match key.trim() {
            "background" => bg = Some(color),
            "foreground" => fg = Some(color),
            _ => {}
        }
    }
    TerminalScheme {
        name: name.to_owned(),
        foreground: fg.ok_or("missing foreground")?,
        background: bg.ok_or("missing background")?,
        ansi,
    }
    .complete()
}

/// Remove a `#` comment that is outside quoted strings.
fn strip_inline_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    for (at, ch) in line.char_indices() {
        match ch {
            '"' | '\'' => {
                if quote == Some(ch) {
                    quote = None;
                } else if quote.is_none() {
                    quote = Some(ch);
                }
            }
            '#' if quote.is_none() => return &line[..at],
            _ => {}
        }
    }
    line
}

/// Parse a Kitty colour config: `background #...`, `foreground #...`, `color0 #...`..`color15`.
pub fn parse_kitty_conf(text: &str, name: &str) -> Result<TerminalScheme, String> {
    let mut fg = None;
    let mut bg = None;
    let mut ansi = [(0u8, 0u8, 0u8); 16];
    for raw in text.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(key) = parts.next() else {
            continue;
        };
        let Some(value) = parts.next() else {
            continue;
        };
        let Some(color) = parse_color_value(value) else {
            continue;
        };
        match key {
            "background" => bg = Some(color),
            "foreground" => fg = Some(color),
            _ => {
                if let Some(index) = key
                    .strip_prefix("color")
                    .and_then(|n| n.parse::<usize>().ok())
                    && index < 16
                {
                    ansi[index] = color;
                }
            }
        }
    }
    TerminalScheme {
        name: name.to_owned(),
        foreground: fg.ok_or("missing foreground")?,
        background: bg.ok_or("missing background")?,
        ansi,
    }
    .complete()
}

fn parse_conf(text: &str, name: &str) -> Result<TerminalScheme, String> {
    if text
        .lines()
        .any(|line| line.trim_start().starts_with("palette"))
        || text.lines().any(|line| line.contains(" = "))
    {
        return parse_ghostty_conf(text, name);
    }
    parse_kitty_conf(text, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lumen-theme-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const ITERM: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Background Color</key>
  <dict>
    <key>Red Component</key><real>0.1</real>
    <key>Green Component</key><real>0.2</real>
    <key>Blue Component</key><real>0.3</real>
  </dict>
  <key>Foreground Color</key>
  <dict>
    <key>Red Component</key><real>0.9</real>
    <key>Green Component</key><real>0.8</real>
    <key>Blue Component</key><real>0.7</real>
  </dict>
  <key>Ansi 0 Color</key>
  <dict>
    <key>Red Component</key><real>0.05</real>
    <key>Green Component</key><real>0.05</real>
    <key>Blue Component</key><real>0.05</real>
  </dict>
  <key>Ansi 1 Color</key>
  <dict>
    <key>Red Component</key><real>1.0</real>
    <key>Green Component</key><real>0.0</real>
    <key>Blue Component</key><real>0.0</real>
  </dict>
  <key>Ansi 15 Color</key>
  <dict>
    <key>Red Component</key><real>1.0</real>
    <key>Green Component</key><real>1.0</real>
    <key>Blue Component</key><real>1.0</real>
  </dict>
</dict>
</plist>
"##;

    const ALACRITTY_TOML: &str = r##"
[colors.primary]
background = "#101820"
foreground = "#f0efe7"

[colors.normal]
black = "#000000"
red = "#ff0000"
green = "#00ff00"
yellow = "#ffff00"
blue = "#0000ff"
magenta = "#ff00ff"
cyan = "#00ffff"
white = "#ffffff"

[colors.bright]
black = "#555555"
red = "#ff5555"
green = "#55ff55"
yellow = "#ffff55"
blue = "#5555ff"
magenta = "#ff55ff"
cyan = "#55ffff"
white = "#ffffff"
"##;

    const ALACRITTY_YAML: &str = r##"
colors:
  primary:
    background: '0x101820'
    foreground: '#f0efe7'
  normal:
    black: '#000000'
    red: '#ff0000'
    green: '#00ff00'
    yellow: '#ffff00'
    blue: '#0000ff'
    magenta: '#ff00ff'
    cyan: '#00ffff'
    white: '#ffffff'
  bright:
    black: '#555555'
    red: '#ff5555'
    green: '#55ff55'
    yellow: '#ffff55'
    blue: '#5555ff'
    magenta: '#ff55ff'
    cyan: '#55ffff'
    white: '#ffffff'
"##;

    const GHOSTTY: &str = r##"
background = #1e1e2e
foreground = #cdd6f4
palette = 0=#45475a
palette = 1=#f38ba8
palette = 15=#bac2de
"##;

    const KITTY: &str = r##"
background #1d2021
foreground #ebdbb2
color0 #282828
color1 #cc241d
color15 #fbf1c7
"##;

    #[test]
    fn hex_colours_parse_and_normalize() {
        assert_eq!(parse_hex_rgba("#f00"), Some((255, 0, 0, 255)));
        assert_eq!(parse_hex_rgba("#11223344"), Some((0x11, 0x22, 0x33, 0x44)));
        assert_eq!(normalize_hex(" #AbCdEf ").as_deref(), Some("#abcdef"));
        assert_eq!(normalize_hex("#12"), None);
        assert_eq!(normalize_hex("nope"), None);
    }

    #[test]
    fn iterm_plist_parser_reads_colours() {
        let scheme = parse_itermcolors(ITERM, "Ocean").unwrap();
        assert_eq!(scheme.background, (26, 51, 77));
        assert_eq!(scheme.foreground, (230, 204, 179));
        assert_eq!(scheme.ansi[0], (13, 13, 13));
        assert_eq!(scheme.ansi[1], (255, 0, 0));
        assert_eq!(scheme.ansi[15], (255, 255, 255));
    }

    #[test]
    fn alacritty_toml_and_yaml_and_ghostty_and_kitty_parse() {
        let toml = parse_alacritty_toml(ALACRITTY_TOML, "Toml").unwrap();
        assert_eq!(toml.background, (0x10, 0x18, 0x20));
        assert_eq!(toml.foreground, (0xf0, 0xef, 0xe7));
        assert_eq!(toml.ansi[1], (255, 0, 0));
        assert_eq!(toml.ansi[12], (0x55, 0x55, 0xff));
        assert_eq!(toml.ansi[15], (255, 255, 255));

        let yaml = parse_alacritty_yaml(ALACRITTY_YAML, "Yaml").unwrap();
        assert_eq!(yaml.background, toml.background);
        assert_eq!(yaml.foreground, toml.foreground);
        assert_eq!(yaml.ansi[12], toml.ansi[12]);
        assert_eq!(yaml.ansi[15], toml.ansi[15]);

        let ghostty = parse_ghostty_conf(GHOSTTY, "Ghost").unwrap();
        assert_eq!(ghostty.background, (0x1e, 0x1e, 0x2e));
        assert_eq!(ghostty.foreground, (0xcd, 0xd6, 0xf4));
        assert_eq!(ghostty.ansi[1], (0xf3, 0x8b, 0xa8));
        assert_eq!(ghostty.ansi[15], (0xba, 0xc2, 0xde));

        let kitty = parse_kitty_conf(KITTY, "Kitty").unwrap();
        assert_eq!(kitty.background, (0x1d, 0x20, 0x21));
        assert_eq!(kitty.foreground, (0xeb, 0xdb, 0xb2));
        assert_eq!(kitty.ansi[1], (0xcc, 0x24, 0x1d));
        assert_eq!(kitty.ansi[15], (0xfb, 0xf1, 0xc7));
    }

    #[test]
    fn theme_files_load_pick_and_reload() {
        let dir = temp("state");
        let themes = dir.join(THEMES_DIR);
        std::fs::create_dir_all(&themes).unwrap();
        let mut state = State::new_with_data_dir(dir.clone());
        assert!(state.custom_themes().is_empty());

        let theme = ThemeFile {
            name: "Moss".to_owned(),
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
        let reloaded = State::new_with_data_dir(dir.clone());
        assert_eq!(reloaded.settings_ui().prefs().theme_id.as_str(), "moss");

        // Editing the file reloads the new name on the next scan.
        let changed = ThemeFile {
            name: "Moss Light".to_owned(),
            dark: false,
            ..theme
        };
        std::fs::write(&path, serde_json::to_string_pretty(&changed).unwrap()).unwrap();
        state.poll_themes();
        assert_eq!(
            state.active_theme().map(|t| t.name.as_str()),
            Some("Moss Light")
        );

        // Cycling returns to the built-in theme.
        state.step_colour_theme(1);
        assert_eq!(state.settings_ui().prefs().theme_id, "");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
