//! State actions for themes and terminal colour schemes.

use super::*;

impl State {
    /// All loaded custom themes, sorted by display name.
    #[must_use]
    pub fn custom_themes(&self) -> &[LoadedTheme] {
        &self.app.settings_ui.themes.loaded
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
            &self.app.settings_ui.prefs.theme_id
        };
        if id.is_empty() {
            return None;
        }
        self.app
            .settings_ui
            .themes
            .loaded
            .iter()
            .find(|loaded| &loaded.id == id)
            .map(|loaded| &loaded.theme)
    }

    /// The theme one appearance uses: its slot, or the single theme chosen elsewhere
    /// (command palette, import) while neither slot has been set.
    pub(super) fn effective_theme_slot(&self, dark: bool) -> String {
        let pane = self.pane_prefs();
        let slots_custom =
            pane.theme_light_slot != "built-in" || pane.theme_dark_slot != "built-in";
        if slots_custom {
            return if dark {
                pane.theme_dark_slot.clone()
            } else {
                pane.theme_light_slot.clone()
            };
        }
        let id = &self.app.settings_ui.prefs.theme_id;
        let matches = self
            .app
            .settings_ui
            .themes
            .loaded
            .iter()
            .any(|loaded| loaded.id == *id && loaded.theme.dark == dark);
        if matches {
            id.clone()
        } else {
            "built-in".to_owned()
        }
    }

    /// Move a single chosen theme into its appearance slot before a slot changes, so picking
    /// one slot does not drop what the other appearance showed.
    pub(crate) fn adopt_theme_slots(&mut self) {
        if self.app.settings_ui.prefs.theme_id.is_empty() {
            return;
        }
        let light = self.effective_theme_slot(false);
        let dark = self.effective_theme_slot(true);
        self.app.settings_ui.prefs.theme_id.clear();
        self.save_prefs();
        self.edit_pane_prefs(|p| {
            p.theme_light_slot = light;
            p.theme_dark_slot = dark;
        });
    }

    /// Options for one appearance slot: Built-in followed by matching custom themes.
    pub fn theme_slot_choices(&self, dark: bool) -> Vec<(String, bool)> {
        let current = &self.effective_theme_slot(dark);
        let mut out = vec![(
            lumen_i18n::tr("settings_a.appearance.builtin").to_owned(),
            current == "built-in",
        )];
        out.extend(
            self.app
                .settings_ui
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
        self.app
            .settings_ui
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
        if self.app.settings_ui.prefs.follow_system_theme {
            self.app
                .settings_ui
                .os_dark
                .load(std::sync::atomic::Ordering::Relaxed)
        } else {
            self.app.theme_dark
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
            .app
            .settings_ui
            .os_dark
            .load(std::sync::atomic::Ordering::Relaxed);
        let os_changed = self.app.settings_ui.prefs.follow_system_theme
            && self.app.settings_ui.os_dark_seen.replace(os_dark) != os_dark;
        if self.app.settings_ui.themes.refresh(&self.host.data_dir) || os_changed {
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
                .app
                .settings_ui
                .themes
                .loaded
                .iter()
                .any(|loaded| loaded.id == id)
        {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.theme_not_found_id",
                &[("id", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&id)))],
            ));
            return;
        }
        self.app.settings_ui.prefs.theme_id = id.to_owned();
        if let Some(theme) = self.active_theme() {
            self.app.theme_dark = theme.dark;
            self.save();
        }
        let message = lumen_i18n::tr_args(
            "state.msg.theme_name",
            &[(
                "name",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(self.active_theme_label()))),
            )],
        );
        if let Err(err) = self.app.settings_ui.prefs.save(&self.host.data_dir) {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.prefs.save_failed",
                &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
            ));
            return;
        }
        self.status = StatusMessage::info(message);
    }

    /// Every colour theme the picker offers: the built-in one first, then each custom theme from
    /// the themes folder. Each entry is its display name and whether it is the active one.
    #[must_use]
    pub fn colour_theme_choices(&self) -> Vec<(String, bool)> {
        let current = &self.app.settings_ui.prefs.theme_id;
        let builtin = if self.app.theme_dark { "Dark" } else { "Light" };
        let mut out = vec![(builtin.to_owned(), current.is_empty())];
        out.extend(
            self.app
                .settings_ui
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
            Some(at) => match self.app.settings_ui.themes.loaded.get(at) {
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
            self.app
                .settings_ui
                .themes
                .loaded
                .iter()
                .map(|loaded| loaded.id.clone()),
        );
        let current = self.app.settings_ui.prefs.theme_id.clone();
        let at = ids.iter().position(|id| *id == current).unwrap_or(0) as i32;
        let len = ids.len() as i32;
        let next = ((at + delta).rem_euclid(len)) as usize;
        let id = ids[next].clone();
        self.set_theme_id(&id);
    }

    /// The terminal colour scheme currently in effect: the active custom theme's terminal
    /// section when it has one, else the chosen built-in palette.
    #[must_use]
    pub fn terminal_colors(&self) -> lumen_terminal::terminal::TerminalColors {
        if let Some(scheme) = self.terminal_scheme() {
            return scheme.colors();
        }
        if self.app.settings_ui.prefs.terminal_follows_app_theme {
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
        self.app.settings_ui.prefs.terminal_palette().colors()
    }

    /// Import a theme or terminal colour scheme from `path`. iTerm2 `.itermcolors`, Alacritty
    /// TOML/YAML, Ghostty and Kitty colour files are converted to a theme JSON; a `.json` theme
    /// file is validated and copied. The imported theme is written under `<data dir>/themes/`
    /// and selected.
    pub fn import_color_scheme(&mut self, path: &str) -> bool {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            self.status =
                StatusMessage::error(lumen_i18n::tr("state.msg.enter_a_colour_scheme_file_path"));
            return false;
        }
        let path = Path::new(trimmed);
        let text = match crate::persist::read_capped_at(path, MAX_IMPORT_BYTES) {
            Ok(text) => text,
            Err(_) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.could_not_read_trimmed_as_a_text_file",
                    &[(
                        "trimmed",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&trimmed)),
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
                    self.status = StatusMessage::error(lumen_i18n::tr_args(
                        "state.msg.invalid_theme_file_stem_err",
                        &[
                            (
                                "stem",
                                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&stem)),
                            ),
                            ("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err))),
                        ],
                    ));
                    return false;
                }
            }
        } else {
            match parse_terminal_scheme(&text, Some(stem)) {
                Ok(scheme) => theme_from_terminal_scheme(stem, &scheme),
                Err(err) => {
                    self.status = StatusMessage::error(lumen_i18n::tr_args(
                        "state.msg.could_not_import_stem_err",
                        &[
                            (
                                "stem",
                                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&stem)),
                            ),
                            ("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err))),
                        ],
                    ));
                    return false;
                }
            }
        };
        let dir = themes_dir(&self.host.data_dir);
        if let Err(err) = std::fs::create_dir_all(&dir) {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.could_not_create_themes_folder_err",
                &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
            ));
            return false;
        }
        let id = theme.id_hint();
        let pretty = match serde_json::to_string_pretty(&theme) {
            Ok(text) => text,
            Err(err) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.could_not_write_theme_err",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                ));
                return false;
            }
        };
        if let Err(err) = lumen_core::fsutil::write_atomic(&dir.join(format!("{id}.json")), pretty)
        {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.could_not_write_theme_err",
                &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
            ));
            return false;
        }
        self.app.settings_ui.themes = ThemesUi::load(&self.host.data_dir);
        self.set_theme_id(&id);
        self.status = StatusMessage::success(lumen_i18n::tr_args(
            "state.msg.imported_theme_arg0",
            &[(
                "arg0",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(theme.name))),
            )],
        ));
        true
    }

    /// Import the Ghostty config at `~/.config/ghostty/config` as a custom theme.
    pub fn import_ghostty_config(&mut self) -> bool {
        let path = lumen_common::host::home_dir()
            .unwrap_or_default()
            .join(".config")
            .join("ghostty")
            .join("config");
        self.import_color_scheme(&path.to_string_lossy())
    }

    /// Import the Kitty config at `~/.config/kitty/kitty.conf` as a custom theme.
    pub fn import_kitty_config(&mut self) -> bool {
        let path = lumen_common::host::home_dir()
            .unwrap_or_default()
            .join(".config")
            .join("kitty")
            .join("kitty.conf");
        self.import_color_scheme(&path.to_string_lossy())
    }

    /// The bundled terminal schemes for the Settings library list.
    #[must_use]
    pub fn bundled_terminal_schemes()
    -> &'static [lumen_terminal::terminal::theme_library::BundledScheme] {
        lumen_terminal::terminal::theme_library::schemes()
    }
}
