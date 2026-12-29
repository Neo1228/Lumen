//! The theme file format and colour helpers.

use super::*;

/// Directory in the data dir holding custom theme files.
pub(crate) const THEMES_DIR: &str = "themes";

/// Larger than any real theme file; anything bigger is skipped.
pub(super) const MAX_THEME_BYTES: u64 = 64 * 1024;

/// Largest colour-scheme file accepted for import.
pub(super) const MAX_IMPORT_BYTES: u64 = 512 * 1024;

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

pub(super) fn default_dark() -> bool {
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

pub(super) fn themes_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(THEMES_DIR)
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

pub(super) fn hex(rgb: (u8, u8, u8)) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb.0, rgb.1, rgb.2)
}

pub(super) fn mix_rgb(a: (u8, u8, u8), b: (u8, u8, u8), percent: f32) -> (u8, u8, u8) {
    let p = percent.clamp(0.0, 100.0);
    let ch = |x: u8, y: u8| {
        (f32::from(x) * p / 100.0 + f32::from(y) * (100.0 - p) / 100.0)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    (ch(a.0, b.0), ch(a.1, b.1), ch(a.2, b.2))
}

pub(super) fn luminance(rgb: (u8, u8, u8)) -> f32 {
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
            return Err(lumen_i18n::tr("korean.msg.theme_needs_a_name"));
        }
        theme.name = theme.name.trim().to_owned();
        for (key, value) in &mut theme.colors {
            let Some(normalized) = normalize_hex(value) else {
                return Err(lumen_i18n::tr_with(
                    "korean.msg.invalid_colour_for",
                    &[("key", &key), ("value", &value)],
                ));
            };
            *value = normalized;
        }
        if let Some(terminal) = &mut theme.terminal {
            let Some(bg) = normalize_hex(&terminal.background) else {
                return Err(lumen_i18n::tr("korean.msg.invalid_terminal_background"));
            };
            let Some(fg) = normalize_hex(&terminal.foreground) else {
                return Err(lumen_i18n::tr("korean.msg.invalid_terminal_foreground"));
            };
            terminal.background = bg;
            terminal.foreground = fg;
            if !terminal.ansi.is_empty() && terminal.ansi.len() != 16 {
                return Err(lumen_i18n::tr("korean.msg.terminal_ansi_needs_16_colours"));
            }
            for (index, value) in terminal.ansi.iter_mut().enumerate() {
                let Some(normalized) = normalize_hex(value) else {
                    return Err(lumen_i18n::tr_with(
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

pub(super) fn slug(name: &str) -> String {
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

pub(super) fn parse_ansi(values: &[String]) -> Option<[(u8, u8, u8); 16]> {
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
