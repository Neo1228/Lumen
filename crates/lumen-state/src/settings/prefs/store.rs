//! Loading, saving and reading the preferences record.

use super::*;

pub(super) const FILE: &str = lumen_core::paths::PREFERENCES_FILE;

/// Larger than any real preferences file; anything bigger is treated as damaged.
pub(super) const MAX_BYTES: u64 = 64 * 1024;

impl Prefs {
    /// Read the file in `dir`; a missing or damaged file gives the defaults (a damaged one is kept
    /// aside so the user's text is not lost to the next save).
    pub(in super::super) fn load(dir: &Path) -> Self {
        let path = dir.join(FILE);
        let mut prefs = match crate::persist::read_capped_at(&path, MAX_BYTES) {
            Ok(text) => {
                if serde_json::from_str::<Self>(&text).is_err() {
                    lumen_core::fsutil::preserve_corrupt(&path);
                }
                Self::parse(&text).unwrap_or_default()
            }
            Err(_) => {
                // Oversized or unreadable: keep it aside too, a default must not overwrite it.
                if path.exists() {
                    lumen_core::fsutil::preserve_corrupt(&path);
                }
                Self::default()
            }
        };
        prefs.file = lumen_core::fsutil::SharedFile::read(&path, &prefs);
        prefs
    }

    fn parse(text: &str) -> Option<Self> {
        let mut prefs = serde_json::from_str::<Self>(text)
            .unwrap_or_else(|_| Self::from_json_keeping_valid_fields(text));
        super::super::window_chrome::apply_legacy_menu_bar(text, &mut prefs);
        Some(prefs)
    }

    /// Rebuild the preferences from a file that does not parse as a whole: every field that is
    /// valid on its own is kept, so one bad value does not reset all the other settings.
    pub(super) fn from_json_keeping_valid_fields(text: &str) -> Self {
        let Ok(serde_json::Value::Object(file)) = serde_json::from_str::<serde_json::Value>(text)
        else {
            return Self::default();
        };
        let Ok(serde_json::Value::Object(mut merged)) = serde_json::to_value(Self::default())
        else {
            return Self::default();
        };
        for (key, value) in file {
            let Some(slot) = merged.get_mut(&key) else {
                continue;
            };
            let previous = std::mem::replace(slot, value);
            let broken =
                serde_json::from_value::<Self>(serde_json::Value::Object(merged.clone())).is_err();
            if let (true, Some(slot)) = (broken, merged.get_mut(&key)) {
                *slot = previous;
            }
        }
        serde_json::from_value(serde_json::Value::Object(merged)).unwrap_or_default()
    }

    /// Write the settings, keeping what other windows changed since they were last read.
    pub(in super::super) fn save(&mut self, dir: &Path) -> Result<(), String> {
        let mut file = std::mem::take(&mut self.file);
        let saved = file.save(&dir.join(FILE), MAX_BYTES, self, Self::parse);
        self.file = file;
        saved.map_err(|err| err.to_string())
    }

    /// Take over what another window saved; true when something changed.
    pub(in super::super) fn refresh(&mut self, dir: &Path) -> bool {
        let mut file = std::mem::take(&mut self.file);
        let changed = file.refresh(&dir.join(FILE), MAX_BYTES, self, Self::parse);
        self.file = file;
        changed
    }

    #[must_use]
    pub fn notifies(&self, event: NotifyEvent) -> bool {
        match event {
            NotifyEvent::TurnComplete => self.notify_turn,
            NotifyEvent::AgentComplete => self.notify_agent,
            NotifyEvent::ApprovalNeeded => self.notify_approval,
            NotifyEvent::Error => self.notify_error,
            NotifyEvent::BackgroundJob => self.notify_job,
            NotifyEvent::TerminalBell => self.notify_terminal_bell,
        }
    }

    /// Auto-save pause after the last edit, clamped to the offered range.
    #[must_use]
    pub fn auto_save_delay_ms(&self) -> u32 {
        self.auto_save_delay_ms
            .clamp(AUTO_SAVE_DELAY_MIN, AUTO_SAVE_DELAY_MAX)
    }

    /// Named family of the editor; empty follows the terminal family.
    #[must_use]
    pub fn editor_font_family(&self) -> Option<&'static str> {
        match self.editor_font_family {
            TerminalFontFamily::Default => self.terminal_font_family.family_name(),
            family => family.family_name(),
        }
    }

    /// Font weight kept to the offered 100..900 range.
    #[must_use]
    pub fn editor_font_weight(&self) -> u16 {
        self.editor_font_weight
            .clamp(EDITOR_WEIGHT_MIN, EDITOR_WEIGHT_MAX)
    }

    /// Row height in pixels for a code editor font size: automatic spacing is
    /// `font_size + 7`, 1..3 scales the font size, >= 8 is pixels.
    #[must_use]
    pub fn editor_row_height(&self, font_size: f32) -> f32 {
        if !font_size.is_finite() || font_size <= 0.0 {
            return lumen_core::layout::VIEWER_ROW_H;
        }
        let value = self.editor_line_height;
        if !value.is_finite() || value <= 0.0 {
            return font_size + 7.0;
        }
        if value >= 8.0 {
            value.clamp(8.0, 72.0).round()
        } else {
            (font_size * value.clamp(EDITOR_LINE_HEIGHT_MIN, EDITOR_LINE_HEIGHT_MAX)).round()
        }
    }

    /// Whether code ligatures are shaped with the current family and mode.
    #[must_use]
    pub fn editor_ligatures_enabled(&self) -> bool {
        match self.editor_ligatures {
            EditorLigatures::Off => false,
            EditorLigatures::On => true,
            EditorLigatures::Auto => self
                .editor_font_family()
                .is_some_and(|family| LIGATURE_FAMILIES.contains(&family)),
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

    /// Named family chosen for the terminal grid; `None` keeps the built-in mono face.
    #[must_use]
    pub fn terminal_font_family(&self) -> Option<&'static str> {
        self.terminal_font_family.family_name()
    }

    #[must_use]
    pub fn terminal_line_height(&self) -> f32 {
        if self.terminal_line_height.is_finite() {
            self.terminal_line_height
                .clamp(TERMINAL_LINE_HEIGHT_MIN, TERMINAL_LINE_HEIGHT_MAX)
        } else {
            TERMINAL_LINE_HEIGHT_DEFAULT
        }
    }

    /// Row height in pixels: font size times line height, rounded to 0.01 px so the
    /// default 14 px × 1.36 resolves to 19.04 px and stays stable across steps.
    #[must_use]
    pub fn terminal_row_height(&self) -> f32 {
        let row = self.terminal_font_size() * self.terminal_line_height();
        (row * 100.0).round() / 100.0
    }

    /// Compact density applies to Settings, Sessions, the app rail, the file tree and menus.
    #[must_use]
    pub fn is_compact(&self) -> bool {
        self.density == Density::Compact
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

    #[must_use]
    pub fn terminal_palette(&self) -> TerminalPalette {
        self.terminal_palette
    }

    /// Session options from the current preferences.
    pub fn terminal_config(&self) -> TerminalConfig {
        TerminalConfig {
            scrollback: Some(self.terminal_scrollback() as usize),
            palette: self.terminal_palette(),
        }
    }

    /// Whether a notification of inbox `kind` is wanted (kinds without a toggle always are).
    #[must_use]
    pub(crate) fn notifies_kind(&self, kind: &str) -> bool {
        NotifyEvent::ALL
            .iter()
            .find(|event| event.kind() == kind)
            .is_none_or(|event| self.notifies(*event))
    }

    /// A removed "Where models run: Cloud" choice meant the endpoint whenever the engine was
    /// Auto; say that with the engine setting itself.
    pub(crate) fn adopt_voice_location(&mut self) {
        if std::mem::take(&mut self.voice_model_location) == 1
            && self.dictation_engine == crate::DictationEngine::Auto
        {
            self.dictation_engine = crate::DictationEngine::Endpoint;
        }
    }

    /// Sound chosen for inbox `kind` (test and other kinds use the turn sound).
    #[must_use]
    pub fn sound_for_kind(&self, kind: &str) -> NotifySound {
        match kind {
            "agent" => self.sound_agent,
            _ => self.sound_turn,
        }
    }
}
