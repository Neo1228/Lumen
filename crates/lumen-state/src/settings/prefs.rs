//! Preferences the session store has no slot for: language, per-event notifications, the default
//! indentation and the terminal shell. They live in `preferences.json` beside the session store so
//! the store's byte-for-byte schema stays as it is.

use std::path::Path;
use std::sync::atomic::Ordering;

use lumen_terminal::daemon::Program;
use lumen_terminal::terminal::{TerminalConfig, TerminalPalette, TerminalSession};
use serde::{Deserialize, Serialize};

use super::SettingsField;
use super::window_chrome::MenuBarMode;
use crate::State;
use crate::i18n::Arg;
use crate::status::StatusMessage;

const FILE: &str = lumen_core::paths::PREFERENCES_FILE;
/// Larger than any real preferences file; anything bigger is treated as damaged.
const MAX_BYTES: u64 = 64 * 1024;
/// Text size defaults and bounds, in pixels.
pub const EDITOR_FONT_DEFAULT: f32 = 13.0;
pub const EDITOR_FONT_MIN: f32 = 9.0;
pub const EDITOR_FONT_MAX: f32 = 24.0;
const EDITOR_FONT_STEP: f32 = 1.0;
pub const TERMINAL_FONT_DEFAULT: f32 = 13.0;
pub const TERMINAL_FONT_MIN: f32 = 9.0;
pub const TERMINAL_FONT_MAX: f32 = 24.0;
const TERMINAL_FONT_STEP: f32 = 0.5;
/// Terminal line height as a multiple of the font size, and its bounds/step.
pub const TERMINAL_LINE_HEIGHT_DEFAULT: f32 = 1.36;
pub const TERMINAL_LINE_HEIGHT_MIN: f32 = 1.0;
pub const TERMINAL_LINE_HEIGHT_MAX: f32 = 2.4;
const TERMINAL_LINE_HEIGHT_STEP: f32 = 0.05;
/// Named terminal font families. Unknown or missing system fonts fall back to the bundled
/// monospace face at render time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TerminalFontFamily {
    #[default]
    Default,
    Menlo,
    SfMono,
    Monaco,
    JetBrainsMono,
    FiraCode,
    CascadiaMono,
    Consolas,
    DejaVuSansMono,
    LiberationMono,
    NotoSansMono,
}

impl<'de> Deserialize<'de> for TerminalFontFamily {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let id = String::deserialize(deserializer)?;
        Ok(Self::from_id(&id).unwrap_or_default())
    }
}

impl TerminalFontFamily {
    pub const ALL: [Self; 11] = [
        Self::Default,
        Self::Menlo,
        Self::SfMono,
        Self::Monaco,
        Self::JetBrainsMono,
        Self::FiraCode,
        Self::CascadiaMono,
        Self::Consolas,
        Self::DejaVuSansMono,
        Self::LiberationMono,
        Self::NotoSansMono,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Menlo => "menlo",
            Self::SfMono => "sf-mono",
            Self::Monaco => "monaco",
            Self::JetBrainsMono => "jetbrains-mono",
            Self::FiraCode => "fira-code",
            Self::CascadiaMono => "cascadia-mono",
            Self::Consolas => "consolas",
            Self::DejaVuSansMono => "dejavu-sans-mono",
            Self::LiberationMono => "liberation-mono",
            Self::NotoSansMono => "noto-sans-mono",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Default => "Built-in",
            Self::Menlo => "Menlo",
            Self::SfMono => "SF Mono",
            Self::Monaco => "Monaco",
            Self::JetBrainsMono => "JetBrains Mono",
            Self::FiraCode => "Fira Code",
            Self::CascadiaMono => "Cascadia Mono",
            Self::Consolas => "Consolas",
            Self::DejaVuSansMono => "DejaVu Sans Mono",
            Self::LiberationMono => "Liberation Mono",
            Self::NotoSansMono => "Noto Sans Mono",
        }
    }

    /// System/bundled family name sent to the renderer (`None` keeps the built-in mono face).
    pub const fn family_name(self) -> Option<&'static str> {
        match self {
            Self::Default => None,
            other => Some(other.label()),
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|family| family.id().eq_ignore_ascii_case(id.trim()))
    }
}
/// Scrollback choices offered in Settings, and the hard clamp for a stored value.
pub const TERMINAL_SCROLLBACK_CHOICES: [u32; 4] = [5_000, 10_000, 25_000, 50_000];
const TERMINAL_SCROLLBACK_MIN: u32 = 1_000;
const TERMINAL_SCROLLBACK_MAX: u32 = 50_000;

/// Interface language: follow the system locale, or force one of the built-in languages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    /// Follow the process locale (`LC_ALL`, `LC_MESSAGES`, `LANG`, `LANGUAGE`).
    System,
    #[default]
    En,
    Ko,
    Zh,
    #[serde(rename = "zh-hant")]
    ZhHant,
    Ja,
    Es,
    Fr,
    Pt,
    Ru,
    Tr,
    De,
}

impl Lang {
    /// Every preference value: System followed by [`crate::Language::ALL`].
    pub const ALL: [Self; 12] = [
        Self::System,
        Self::En,
        Self::Ko,
        Self::Zh,
        Self::ZhHant,
        Self::Ja,
        Self::Es,
        Self::Fr,
        Self::Pt,
        Self::Ru,
        Self::Tr,
        Self::De,
    ];

    /// The language written in itself, as shown in the language switch; `System` is translated by
    /// the view (`settings.system`).
    pub const fn native_name(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::En => crate::Language::En.native_name(),
            Self::Ko => crate::Language::Ko.native_name(),
            Self::Zh => crate::Language::Zh.native_name(),
            Self::ZhHant => crate::Language::ZhHant.native_name(),
            Self::Ja => crate::Language::Ja.native_name(),
            Self::Es => crate::Language::Es.native_name(),
            Self::Fr => crate::Language::Fr.native_name(),
            Self::Pt => crate::Language::Pt.native_name(),
            Self::Ru => crate::Language::Ru.native_name(),
            Self::Tr => crate::Language::Tr.native_name(),
            Self::De => crate::Language::De.native_name(),
        }
    }

    /// The catalog key used for the selector row (`settings.lang.<code>`).
    pub const fn catalog_key(self) -> &'static str {
        match self {
            Self::System => "settings.lang.system",
            Self::En => "settings.lang.en",
            Self::Ko => "settings.lang.ko",
            Self::Zh => "settings.lang.zh",
            Self::ZhHant => "settings.lang.zh_hant",
            Self::Ja => "settings.lang.ja",
            Self::Es => "settings.lang.es",
            Self::Fr => "settings.lang.fr",
            Self::Pt => "settings.lang.pt",
            Self::Ru => "settings.lang.ru",
            Self::Tr => "settings.lang.tr",
            Self::De => "settings.lang.de",
        }
    }

    /// The concrete language this preference resolves to.
    pub fn resolve(self) -> crate::Language {
        crate::i18n::resolve(self)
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

/// Line endings written by the editor on save (`auto` leaves existing endings unchanged).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EditorEndOfLine {
    #[default]
    Auto,
    Lf,
    Crlf,
}

impl EditorEndOfLine {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Lf, Self::Crlf];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Lf => "lf",
            Self::Crlf => "crlf",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Lf => "LF",
            Self::Crlf => "CRLF",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.id() == id)
    }
}

/// Ligature shaping mode of the editor code faces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EditorLigatures {
    #[default]
    Off,
    Auto,
    On,
}

impl EditorLigatures {
    pub const ALL: [Self; 3] = [Self::Off, Self::Auto, Self::On];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Auto => "Auto",
            Self::On => "On",
        }
    }
}

/// The layout a diff opens in from Settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiffDefaultView {
    #[default]
    Inline,
    SideBySide,
}

impl DiffDefaultView {
    pub const ALL: [Self; 2] = [Self::Inline, Self::SideBySide];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Inline => "Inline",
            Self::SideBySide => "Side-by-side",
        }
    }
}

/// How a Markdown file opens in the viewer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MarkdownDefaultView {
    Source,
    #[default]
    Preview,
    Split,
}

impl MarkdownDefaultView {
    pub const ALL: [Self; 3] = [Self::Source, Self::Preview, Self::Split];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Source => "Source",
            Self::Preview => "Preview",
            Self::Split => "Split",
        }
    }
}

/// Auto-save delay defaults and bounds, in milliseconds.
pub const AUTO_SAVE_DELAY_DEFAULT: u32 = 1000;
pub const AUTO_SAVE_DELAY_MIN: u32 = 250;
pub const AUTO_SAVE_DELAY_MAX: u32 = 10_000;
pub const AUTO_SAVE_DELAY_STEP: u32 = 250;
/// Editor font weight defaults and bounds.
pub const EDITOR_WEIGHT_DEFAULT: u16 = 400;
pub const EDITOR_WEIGHT_MIN: u16 = 100;
pub const EDITOR_WEIGHT_MAX: u16 = 900;
/// Editor line height multiplier bounds; values >= 8 are pixels.
pub const EDITOR_LINE_HEIGHT_MIN: f32 = 1.0;
pub const EDITOR_LINE_HEIGHT_MAX: f32 = 3.0;
/// Named families known to ship coding ligatures (Auto enables for these).
const LIGATURE_FAMILIES: [&str; 5] = [
    "JetBrains Mono",
    "Fira Code",
    "Cascadia Mono",
    "Victor Mono",
    "Iosevka",
];

/// Sound played with a completion notification (macOS system sounds).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotifySound {
    None,
    #[default]
    Glass,
    Ping,
    Pop,
    Submarine,
    Tink,
    Basso,
    Blow,
    Bottle,
    Frog,
    Funk,
    Hero,
    Morse,
    Purr,
    Sosumi,
}

impl NotifySound {
    pub const ALL: [Self; 15] = [
        Self::Glass,
        Self::Ping,
        Self::Pop,
        Self::Submarine,
        Self::Tink,
        Self::Basso,
        Self::Blow,
        Self::Bottle,
        Self::Frog,
        Self::Funk,
        Self::Hero,
        Self::Morse,
        Self::Purr,
        Self::Sosumi,
        Self::None,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Glass => "Glass",
            Self::Ping => "Ping",
            Self::Pop => "Pop",
            Self::Submarine => "Submarine",
            Self::Tink => "Tink",
            Self::Basso => "Basso",
            Self::Blow => "Blow",
            Self::Bottle => "Bottle",
            Self::Frog => "Frog",
            Self::Funk => "Funk",
            Self::Hero => "Hero",
            Self::Morse => "Morse",
            Self::Purr => "Purr",
            Self::Sosumi => "Sosumi",
        }
    }

    /// The macOS system sound file name, when a sound is chosen.
    pub const fn file_stem(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            other => Some(other.label()),
        }
    }

    pub fn next(self) -> Self {
        let all = Self::ALL;
        let at = all.iter().position(|sound| *sound == self).unwrap_or(0);
        all[(at + 1) % all.len()]
    }
}

/// How reduced motion is decided.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReduceMotion {
    /// Follow the operating system setting (macOS Reduce Motion). Default.
    #[default]
    System,
    /// Reduce motion regardless of the operating system.
    Reduced,
    /// Keep full motion regardless of the operating system.
    Full,
}

impl ReduceMotion {
    pub const ALL: [Self; 3] = [Self::System, Self::Reduced, Self::Full];

    pub const fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Reduced => "Reduced",
            Self::Full => "Full",
        }
    }
}

/// An event a desktop notification can be raised for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotifyEvent {
    TurnComplete,
    AgentComplete,
    ApprovalNeeded,
    Error,
    BackgroundJob,
    TerminalBell,
}

impl NotifyEvent {
    pub const ALL: [Self; 6] = [
        Self::TurnComplete,
        Self::AgentComplete,
        Self::ApprovalNeeded,
        Self::Error,
        Self::BackgroundJob,
        Self::TerminalBell,
    ];

    /// The `kind` string the inbox stores for the event.
    pub const fn kind(self) -> &'static str {
        match self {
            Self::TurnComplete => "turn",
            Self::AgentComplete => "agent",
            Self::ApprovalNeeded => "approval",
            Self::Error => "error",
            Self::BackgroundJob => "job",
            Self::TerminalBell => "bell",
        }
    }

    /// Settings row title for the event.
    pub const fn label(self) -> &'static str {
        match self {
            Self::TurnComplete => "Turn complete",
            Self::AgentComplete => "Agent complete",
            Self::ApprovalNeeded => "Approval needed",
            Self::Error => "Error",
            Self::BackgroundJob => "Background job done",
            Self::TerminalBell => "Terminal bell",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub lang: Lang,
    pub notify_turn: bool,
    pub notify_agent: bool,
    /// Approval requests waiting on a tool call.
    pub notify_approval: bool,
    /// Errors: failed turns, failed file jobs and lost background commands.
    pub notify_error: bool,
    /// Long file operations finishing off the UI thread.
    pub notify_job: bool,
    /// A terminal bell in an unfocused pane.
    pub notify_terminal_bell: bool,
    /// Manual do-not-disturb switch.
    pub dnd: bool,
    /// Notifications for hidden workspaces; unread badge on the Dock icon.
    pub notify_hidden_workspaces: bool,
    pub dock_unread: bool,
    pub perf_disk_notice: bool,
    pub perf_tabs_notice: bool,
    pub perf_history_notice: bool,
    /// Scheduled quiet hours in local time (silences banners and sound, not the inbox).
    pub quiet_hours: bool,
    pub quiet_start: u16,
    pub quiet_end: u16,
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
    /// Named monospace family for the terminal grid.
    pub terminal_font_family: TerminalFontFamily,
    /// Terminal row height as a multiple of the font size.
    pub terminal_line_height: f32,
    /// Wrap long lines in the file viewer and editor; off scrolls sideways instead.
    pub word_wrap: bool,
    /// Draw the compressed code minimap beside the editor.
    pub editor_minimap: bool,
    /// Show inline git blame annotations beside editor lines.
    pub editor_inline_blame: bool,
    /// Id of the bundled terminal colour scheme in use; empty means the named palette.
    pub terminal_scheme: String,
    /// External formatter command per language id or extension (`{file}` and `{relative}` placeholders).
    pub editor_formatters: std::collections::BTreeMap<String, String>,
    /// History rows the terminal keeps (at the session's width).
    pub terminal_scrollback: u32,
    /// Copy a terminal mouse selection to the clipboard as soon as it is released.
    pub terminal_copy_on_select: bool,
    /// Named terminal colour scheme (foreground, background and ANSI palette).
    pub terminal_palette: TerminalPalette,
    /// Suppress desktop banners while the window is focused.
    pub suppress_when_focused: bool,
    /// Play a system sound with desktop notifications (macOS).
    pub notify_sound: bool,
    /// Sound for a finished turn.
    pub sound_turn: NotifySound,
    /// Sound for a finished agent.
    pub sound_agent: NotifySound,
    /// Motion preference: follow the OS, or force reduced/full motion.
    pub reduce_motion: ReduceMotion,
    /// Follow the OS light/dark appearance live instead of the stored dark/light choice.
    pub follow_system_theme: bool,
    /// Active custom theme file id; empty uses the built-in dark/light theme.
    pub theme_id: String,
    /// Where the File, Edit, View, Go, Window and Help menus live (system bar, window or none).
    /// Files written before this setting stored `menu_bar: false` to hide the bar.
    pub menu_bar_mode: MenuBarMode,
    /// Blur the desktop behind the window chrome (macOS); chat, editor and terminal stay opaque.
    pub window_translucency: bool,
    /// Dictation transcription engine: automatic, local whisper-cli or an endpoint.
    pub dictation_engine: crate::dictation::DictationEngine,
    /// Voice model location (0 local, 1 cloud) and vocabulary terms.
    pub voice_model_location: u8,
    pub voice_vocabulary: String,
    /// Notification sound volume (0-100) and custom sound file path.
    pub notification_volume: u8,
    pub notification_custom_file: String,
    /// Spoken language sent to the transcriber.
    pub dictation_language: crate::dictation::DictationLanguage,
    /// OpenAI-compatible transcription endpoint; empty derives it from the active provider.
    pub dictation_endpoint: String,
    /// Transcription model name for the endpoint (`whisper-1` when empty).
    pub dictation_model: String,
    /// Path to a whisper.cpp ggml model file for local transcription.
    pub dictation_whisper_model: String,
    /// Stop recording after a pause once speech was heard (energy VAD).
    pub dictation_silence_stop: bool,
    /// Whether the product tour has been completed or skipped.
    pub tour_seen: bool,
    /// Which tab the tab-cycling shortcuts move to.
    pub tab_order: super::TabOrder,
    /// Single-clicking a file opens it in a reusable preview tab (italic title).
    pub preview_tabs: bool,
    /// Keep files, Markdown previews and diffs in the right inspector instead of centre tabs.
    pub open_files_in_side_panel: bool,
    /// Save the open file after a short pause in typing.
    pub auto_save: bool,
    /// Pause after the last edit before auto save writes, in milliseconds.
    pub auto_save_delay_ms: u32,
    /// Named monospace family of the code editor; Default follows the terminal font.
    pub editor_font_family: TerminalFontFamily,
    /// Code editor font weight (100..900; 400 regular).
    pub editor_font_weight: u16,
    /// Code editor line height: 0 automatic, 1..3 font-size multiplier, or >= 8 pixels.
    pub editor_line_height: f32,
    /// Shape code editor ligatures off, automatically for known families, or on.
    pub editor_ligatures: EditorLigatures,
    /// Line endings the editor writes on save.
    pub editor_end_of_line: EditorEndOfLine,
    /// Diff layout new diffs open in.
    pub diff_default_view: DiffDefaultView,
    /// Wrap long lines in new diffs.
    pub diff_wrap_lines: bool,
    /// Show the whole file with unchanged regions folded in new diffs.
    pub diff_collapse_unchanged: bool,
    /// View Markdown files open in.
    pub markdown_default_view: MarkdownDefaultView,
    /// Let the terminal palette follow the app light/dark theme (Paper / Midnight).
    pub terminal_follows_app_theme: bool,
    /// Ask before closing a chat with a running turn or a terminal with a running command.
    pub confirm_close_running: bool,
    /// Ask before closing a pinned tab.
    pub confirm_close_pinned: bool,
    /// Ask before removing an automation.
    pub confirm_delete_automation: bool,
    /// Ask before deleting a chat or artifact, or force-pushing a branch.
    pub confirm_delete_chat: bool,
    pub confirm_delete_artifact: bool,
    pub confirm_force_push: bool,
    /// SetPanesC43: opt-in state for anonymous usage data. Off by default; Lumen has no
    /// telemetry endpoint, so nothing is sent either way.
    pub telemetry_opted_in: bool,
    /// Managed agent status hooks installed in each CLI config (opt-in, after consent).
    pub agent_status_hooks: bool,
    /// The user accepted the agent status hooks consent dialog.
    pub agent_status_hooks_consented: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            lang: Lang::System,
            notify_turn: true,
            notify_agent: true,
            notify_approval: true,
            notify_error: true,
            notify_job: true,
            notify_terminal_bell: false,
            dnd: false,
            notify_hidden_workspaces: true,
            dock_unread: false,
            perf_disk_notice: true,
            perf_tabs_notice: true,
            perf_history_notice: true,
            quiet_hours: false,
            quiet_start: crate::notify::QUIET_HOURS_DEFAULT_START,
            quiet_end: crate::notify::QUIET_HOURS_DEFAULT_END,
            indent_width: 0,
            terminal_shell: String::new(),
            density: Density::Comfortable,
            editor_font_size: EDITOR_FONT_DEFAULT,
            terminal_font_size: TERMINAL_FONT_DEFAULT,
            terminal_font_family: TerminalFontFamily::Default,
            terminal_line_height: TERMINAL_LINE_HEIGHT_DEFAULT,
            word_wrap: true,
            editor_minimap: false,
            editor_inline_blame: false,
            terminal_scheme: String::new(),
            editor_formatters: std::collections::BTreeMap::new(),
            terminal_scrollback: 5_000,
            terminal_copy_on_select: false,
            terminal_palette: TerminalPalette::Midnight,
            suppress_when_focused: true,
            notify_sound: true,
            sound_turn: NotifySound::Glass,
            sound_agent: NotifySound::Hero,
            reduce_motion: ReduceMotion::System,
            follow_system_theme: true,
            theme_id: String::new(),
            menu_bar_mode: MenuBarMode::default(),
            window_translucency: false,
            dictation_engine: crate::dictation::DictationEngine::Auto,
            voice_model_location: 0,
            voice_vocabulary: String::new(),
            notification_volume: 70,
            notification_custom_file: String::new(),
            dictation_language: crate::dictation::DictationLanguage::Auto,
            dictation_endpoint: String::new(),
            dictation_model: String::new(),
            dictation_whisper_model: String::new(),
            dictation_silence_stop: false,
            tour_seen: false,
            tab_order: super::TabOrder::MostRecent,
            preview_tabs: true,
            open_files_in_side_panel: false,
            auto_save: false,
            auto_save_delay_ms: AUTO_SAVE_DELAY_DEFAULT,
            editor_font_family: TerminalFontFamily::Default,
            editor_font_weight: EDITOR_WEIGHT_DEFAULT,
            editor_line_height: 0.0,
            editor_ligatures: EditorLigatures::Off,
            editor_end_of_line: EditorEndOfLine::Auto,
            diff_default_view: DiffDefaultView::Inline,
            diff_wrap_lines: false,
            diff_collapse_unchanged: false,
            markdown_default_view: MarkdownDefaultView::Preview,
            terminal_follows_app_theme: true,
            confirm_close_running: true,
            confirm_close_pinned: true,
            confirm_delete_automation: true,
            confirm_delete_chat: true,
            confirm_delete_artifact: true,
            confirm_force_push: true,
            telemetry_opted_in: false,
            agent_status_hooks: false,
            agent_status_hooks_consented: false,
        }
    }
}

impl Prefs {
    /// Read the file in `dir`; a missing or damaged file gives the defaults (a damaged one is kept
    /// aside so the user's text is not lost to the next save).
    pub(super) fn load(dir: &Path) -> Self {
        let path = dir.join(FILE);
        match crate::persist::read_capped_at(&path, MAX_BYTES) {
            Ok(text) => match serde_json::from_str::<Self>(&text) {
                Ok(mut prefs) => {
                    super::window_chrome::apply_legacy_menu_bar(&text, &mut prefs);
                    prefs
                }
                Err(_) => {
                    lumen_core::fsutil::preserve_corrupt(&path);
                    let mut prefs = Self::from_json_keeping_valid_fields(&text);
                    super::window_chrome::apply_legacy_menu_bar(&text, &mut prefs);
                    prefs
                }
            },
            Err(_) => {
                // Oversized or unreadable: keep it aside too, a default must not overwrite it.
                if path.exists() {
                    lumen_core::fsutil::preserve_corrupt(&path);
                }
                Self::default()
            }
        }
    }

    /// Rebuild the preferences from a file that does not parse as a whole: every field that is
    /// valid on its own is kept, so one bad value does not reset all the other settings.
    fn from_json_keeping_valid_fields(text: &str) -> Self {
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

    /// Sound chosen for inbox `kind` (test and other kinds use the turn sound).
    #[must_use]
    pub fn sound_for_kind(&self, kind: &str) -> NotifySound {
        match kind {
            "agent" => self.sound_agent,
            _ => self.sound_turn,
        }
    }
}

impl State {
    pub(crate) fn save_prefs(&mut self) {
        if let Err(err) = self.settings_ui.prefs.save(&self.data_dir) {
            self.status = StatusMessage::error(crate::i18n::text_args(
                self.lang(),
                "state.prefs.save_failed",
                &[("err", Arg::Str(&err))],
            ));
        }
    }

    pub fn set_suppress_when_focused(&mut self, on: bool) {
        self.settings_ui.prefs.suppress_when_focused = on;
        self.save_prefs();
    }

    pub fn set_auto_save_delay_ms(&mut self, ms: u32) {
        self.settings_ui.prefs.auto_save_delay_ms =
            ms.clamp(AUTO_SAVE_DELAY_MIN, AUTO_SAVE_DELAY_MAX);
        self.settings_ui.general.autosave_seen = None;
        self.save_prefs();
    }

    pub fn step_auto_save_delay_ms(&mut self, delta: i32) {
        let current = i64::from(self.settings_ui.prefs.auto_save_delay_ms());
        let next = current + i64::from(delta) * i64::from(AUTO_SAVE_DELAY_STEP);
        self.set_auto_save_delay_ms(u32::try_from(next.clamp(0, i64::from(u32::MAX))).unwrap_or(0));
    }

    pub fn set_editor_font_family(&mut self, family: TerminalFontFamily) {
        self.settings_ui.prefs.editor_font_family = family;
        self.save_prefs();
    }

    pub fn set_editor_font_weight(&mut self, weight: u16) {
        self.settings_ui.prefs.editor_font_weight =
            weight.clamp(EDITOR_WEIGHT_MIN, EDITOR_WEIGHT_MAX);
        self.save_prefs();
    }

    pub fn step_editor_font_weight(&mut self, delta: i16) {
        let current = i32::from(self.settings_ui.prefs.editor_font_weight());
        let next = current + i32::from(delta) * 100;
        self.set_editor_font_weight(u16::try_from(next.clamp(100, 900)).unwrap_or(400));
    }

    pub fn set_editor_line_height(&mut self, value: f32) {
        let value = if value.is_finite() {
            if value <= 0.0 {
                0.0
            } else if value >= 8.0 {
                value.clamp(8.0, 72.0)
            } else {
                value.clamp(EDITOR_LINE_HEIGHT_MIN, EDITOR_LINE_HEIGHT_MAX)
            }
        } else {
            0.0
        };
        self.settings_ui.prefs.editor_line_height = value;
        self.save_prefs();
    }

    pub fn step_editor_line_height(&mut self, delta: f32) {
        let current = self.settings_ui.prefs.editor_line_height;
        let next = if current <= 0.0 {
            if delta > 0.0 { 1.0 } else { 0.0 }
        } else if current >= 8.0 {
            current + delta * 2.0
        } else {
            current + delta * 0.1
        };
        if next < EDITOR_LINE_HEIGHT_MIN && next > 0.0 {
            self.set_editor_line_height(0.0);
        } else {
            self.set_editor_line_height(next);
        }
    }

    pub fn set_editor_ligatures(&mut self, mode: EditorLigatures) {
        self.settings_ui.prefs.editor_ligatures = mode;
        self.save_prefs();
    }

    pub fn set_editor_end_of_line(&mut self, mode: EditorEndOfLine) {
        self.settings_ui.prefs.editor_end_of_line = mode;
        self.save_prefs();
    }

    pub fn set_diff_default_view(&mut self, view: DiffDefaultView) {
        self.settings_ui.prefs.diff_default_view = view;
        self.save_prefs();
    }

    pub fn set_diff_wrap_lines(&mut self, on: bool) {
        self.settings_ui.prefs.diff_wrap_lines = on;
        self.save_prefs();
    }

    pub fn set_diff_collapse_unchanged(&mut self, on: bool) {
        self.settings_ui.prefs.diff_collapse_unchanged = on;
        self.save_prefs();
    }

    pub fn set_markdown_default_view(&mut self, view: MarkdownDefaultView) {
        self.settings_ui.prefs.markdown_default_view = view;
        self.save_prefs();
    }

    pub fn set_terminal_follows_app_theme(&mut self, on: bool) {
        self.settings_ui.prefs.terminal_follows_app_theme = on;
        self.apply_terminal_preferences();
        self.save_prefs();
    }

    pub fn set_density(&mut self, density: Density) {
        self.settings_ui.prefs.density = density;
        self.save_prefs();
        let value = match density {
            Density::Comfortable => {
                crate::i18n::text(self.lang(), "state.prefs.density.comfortable")
            }
            Density::Compact => crate::i18n::text(self.lang(), "state.prefs.density.compact"),
        };
        self.status = StatusMessage::info(crate::i18n::text_args(
            self.lang(),
            "state.prefs.density",
            &[("value", Arg::Str(&value))],
        ));
    }

    /// Row height of the code viewer and editor for the current font size and line-height pref.
    #[must_use]
    pub fn editor_row_height(&self) -> f32 {
        let prefs = self.settings_ui.prefs();
        prefs.editor_row_height(prefs.editor_font_size())
    }

    pub fn set_editor_font_size(&mut self, size: f32) {
        let size = (size.clamp(EDITOR_FONT_MIN, EDITOR_FONT_MAX) * 2.0).round() / 2.0;
        self.settings_ui.prefs.editor_font_size = size;
        // Row wrap depends on the text width, so the cached row index and marks are rebuilt.
        self.tools.metrics = std::cell::RefCell::new(crate::editor::EditorMetrics::default());
        self.save_prefs();
        let size_text = format!("{size}");
        self.status = StatusMessage::info(crate::i18n::text_args(
            self.lang(),
            "state.prefs.editor_font",
            &[("size", Arg::Str(&size_text))],
        ));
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
        let size_text = format!("{size}");
        self.status = StatusMessage::info(crate::i18n::text_args(
            self.lang(),
            "state.prefs.terminal_font",
            &[("size", Arg::Str(&size_text))],
        ));
    }

    pub fn step_terminal_font_size(&mut self, delta: f32) {
        self.set_terminal_font_size(
            self.settings_ui.prefs.terminal_font_size() + delta * TERMINAL_FONT_STEP,
        );
    }

    pub fn set_terminal_font_family(&mut self, family: TerminalFontFamily) {
        self.settings_ui.prefs.terminal_font_family = family;
        self.save_prefs();
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.terminal_font_arg0",
            &[("arg0", Arg::Str(&crate::i18n::display_arg(&family.label())))],
        ));
    }

    pub fn set_terminal_line_height(&mut self, height: f32) {
        let height = if height.is_finite() {
            height.clamp(TERMINAL_LINE_HEIGHT_MIN, TERMINAL_LINE_HEIGHT_MAX)
        } else {
            TERMINAL_LINE_HEIGHT_DEFAULT
        };
        let height = (height * 100.0).round() / 100.0;
        self.settings_ui.prefs.terminal_line_height = height;
        self.save_prefs();
        let px = self.settings_ui.prefs().terminal_row_height();
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.terminal_line_height_px_px",
            &[("px", Arg::Str(&format!("{px:.0}")))],
        ));
    }

    pub fn step_terminal_line_height(&mut self, delta: f32) {
        self.set_terminal_line_height(
            self.settings_ui.prefs.terminal_line_height() + delta * TERMINAL_LINE_HEIGHT_STEP,
        );
    }

    pub fn set_editor_minimap(&mut self, on: bool) {
        self.settings_ui.prefs.editor_minimap = on;
        self.save_prefs();
    }

    pub fn set_editor_inline_blame(&mut self, on: bool) {
        self.settings_ui.prefs.editor_inline_blame = on;
        self.save_prefs();
    }

    /// Set (or clear with an empty command) the external formatter for `language`
    /// (a language id or file extension, without the dot).
    pub fn set_editor_formatter(&mut self, language: &str, command: &str) {
        let key = language.trim().trim_start_matches('.').to_ascii_lowercase();
        if key.is_empty() {
            return;
        }
        let command = command.trim();
        if command.is_empty() {
            self.settings_ui.prefs.editor_formatters.remove(&key);
        } else {
            self.settings_ui
                .prefs
                .editor_formatters
                .insert(key, command.to_owned());
        }
        self.save_prefs();
    }

    pub fn set_word_wrap(&mut self, on: bool) {
        self.settings_ui.prefs.word_wrap = on;
        self.tools.metrics = std::cell::RefCell::new(crate::editor::EditorMetrics::default());
        self.save_prefs();
        let id = if on {
            "state.prefs.word_wrap_on"
        } else {
            "state.prefs.word_wrap_off"
        };
        self.status = StatusMessage::info(crate::i18n::text(self.lang(), id));
    }

    pub fn set_terminal_scrollback(&mut self, rows: u32) {
        let rows = rows.clamp(TERMINAL_SCROLLBACK_MIN, TERMINAL_SCROLLBACK_MAX);
        self.settings_ui.prefs.terminal_scrollback = rows;
        self.settings_set_text(SettingsField::TerminalScrollback, &rows.to_string());
        self.apply_terminal_preferences();
        self.save_prefs();
        self.status = StatusMessage::info(crate::i18n::text_args(
            self.lang(),
            "a11y_i18n.plural.state.prefs.scrollback",
            &[("n", Arg::Usize(usize::try_from(rows).unwrap_or(0)))],
        ));
    }

    /// Whether the Scrollback rows control shows the custom field: the Custom segment was chosen,
    /// or the stored row count matches none of the presets (an edited file, an older build).
    #[must_use]
    pub fn terminal_scrollback_is_custom(&self) -> bool {
        self.pane_prefs().terminal_scrollback_custom
            || !TERMINAL_SCROLLBACK_CHOICES.contains(&self.settings_ui.prefs.terminal_scrollback())
    }

    /// Switch the Scrollback rows control between the preset segments and the custom field.
    pub fn set_terminal_scrollback_custom(&mut self, custom: bool) {
        self.edit_pane_prefs(|p| p.terminal_scrollback_custom = custom);
        if custom {
            let rows = self.settings_ui.prefs.terminal_scrollback();
            self.settings_set_text(SettingsField::TerminalScrollback, &rows.to_string());
            self.settings_focus_field(SettingsField::TerminalScrollback);
        } else {
            self.settings_blur();
        }
    }

    /// Apply the custom scrollback field, reverting the text when it is not a number.
    pub(crate) fn commit_terminal_scrollback_field(&mut self) {
        let text = self
            .settings_ui
            .text(SettingsField::TerminalScrollback)
            .trim()
            .to_owned();
        if let Ok(rows) = text.parse::<u32>() {
            self.set_terminal_scrollback(rows);
        } else {
            let current = self.settings_ui.prefs.terminal_scrollback();
            self.settings_set_text(SettingsField::TerminalScrollback, &current.to_string());
        }
    }

    /// Use bundled colour scheme `id` for terminals; an empty or unknown id returns to the
    /// named palette.
    pub fn set_terminal_scheme(&mut self, id: &str) {
        let known = lumen_terminal::terminal::theme_library::find(id);
        self.settings_ui.prefs.terminal_scheme =
            known.map(|scheme| scheme.id.to_owned()).unwrap_or_default();
        self.apply_terminal_preferences();
        self.save_prefs();
        self.status = match known {
            Some(scheme) => StatusMessage::info(crate::i18n::tr_args(
                "state.msg.terminal_scheme_arg0",
                &[("arg0", Arg::Str(&crate::i18n::display_arg(&scheme.label)))],
            )),
            None => StatusMessage::info(crate::i18n::tr("state.msg.terminal_scheme_default")),
        };
    }

    /// The bundled scheme in use, if one is chosen.
    #[must_use]
    pub fn terminal_scheme(
        &self,
    ) -> Option<&'static lumen_terminal::terminal::theme_library::BundledScheme> {
        lumen_terminal::terminal::theme_library::find(&self.settings_ui.prefs.terminal_scheme)
    }

    pub fn set_terminal_palette(&mut self, palette: TerminalPalette) {
        self.settings_ui.prefs.terminal_scheme.clear();
        self.settings_ui.prefs.terminal_palette = palette;
        // A palette picked by hand wins over the light/dark pairing.
        self.settings_ui.prefs.terminal_follows_app_theme = false;
        self.apply_terminal_preferences();
        self.save_prefs();
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.terminal_palette_arg0",
            &[(
                "arg0",
                Arg::Str(&crate::i18n::display_arg(&palette.label())),
            )],
        ));
    }

    pub fn set_terminal_copy_on_select(&mut self, on: bool) {
        self.settings_ui.prefs.terminal_copy_on_select = on;
        self.save_prefs();
        let id = if on {
            "state.prefs.copy_on_select_on"
        } else {
            "state.prefs.copy_on_select_off"
        };
        self.status = StatusMessage::info(crate::i18n::text(self.lang(), id));
    }

    /// SetPanesC43: record the telemetry opt-in choice (off by default; nothing is sent).
    pub fn set_telemetry_opt_in(&mut self, on: bool) {
        self.settings_ui.prefs.telemetry_opted_in = on;
        self.save_prefs();
        self.set_telemetry_choice(on);
        self.status = StatusMessage::info(crate::i18n::tr(if on {
            "state.msg.telemetry_opted_in_saved"
        } else {
            "state.msg.telemetry_opted_out_saved"
        }));
    }

    pub fn set_notify_sound(&mut self, on: bool) {
        self.settings_ui.prefs.notify_sound = on;
        self.save_prefs();
        let id = if on {
            "state.prefs.sounds_on"
        } else {
            "state.prefs.sounds_off"
        };
        self.status = StatusMessage::info(crate::i18n::text(self.lang(), id));
    }

    /// Set the sound used for `event`.
    pub fn set_default_notify_sound(&mut self, sound: NotifySound) {
        self.settings_ui.prefs.sound_turn = sound;
        self.settings_ui.prefs.sound_agent = sound;
        self.save_prefs();
    }

    pub fn set_notification_volume(&mut self, value: u8) {
        self.settings_ui.prefs.notification_volume = value.min(100);
        self.save_prefs();
    }

    pub fn notification_custom_file_hint(&mut self) {
        self.status = StatusMessage::info(crate::i18n::tr("settings_a.notify.custom_file"));
    }

    pub fn set_notification_custom_file(&mut self, path: &str) {
        self.settings_ui.prefs.notification_custom_file = path.trim().to_owned();
        self.save_prefs();
    }

    pub fn set_notify_sound_choice(&mut self, event: NotifyEvent, sound: NotifySound) {
        match event {
            NotifyEvent::TurnComplete => self.settings_ui.prefs.sound_turn = sound,
            NotifyEvent::AgentComplete => self.settings_ui.prefs.sound_agent = sound,
            _ => return,
        }
        self.save_prefs();
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.arg0_sound_arg1",
            &[
                ("arg0", Arg::Str(&crate::i18n::display_arg(&event.label()))),
                ("arg1", Arg::Str(&crate::i18n::display_arg(&sound.label()))),
            ],
        ));
    }

    /// Cycle the sound used for `event`.
    pub fn cycle_notify_sound(&mut self, event: NotifyEvent) {
        let current = self.settings_ui.prefs.sound_for_kind(event.kind());
        self.set_notify_sound_choice(event, current.next());
    }

    /// In-app reduced-motion preference.
    pub fn set_reduce_motion(&mut self, mode: ReduceMotion) {
        self.settings_ui.prefs.reduce_motion = mode;
        self.save_prefs();
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.motion_arg0",
            &[("arg0", Arg::Str(&crate::i18n::display_arg(&mode.label())))],
        ));
    }

    /// Whether motion should be reduced right now: the in-app setting, or the OS setting.
    #[must_use]
    pub fn reduce_motion_effective(&self) -> bool {
        if self.pane_prefs().appearance_reduce_effects {
            return true;
        }
        match self.settings_ui.prefs.reduce_motion {
            ReduceMotion::Reduced => true,
            ReduceMotion::Full => false,
            ReduceMotion::System => self.settings_ui.os_reduce_motion.load(Ordering::Relaxed),
        }
    }

    /// Repaint when the OS Reduce Motion or High Contrast poller changed a flag.
    pub(crate) fn sync_os_accessibility(&mut self) -> bool {
        let reduced = self.settings_ui.os_reduce_motion.load(Ordering::Relaxed);
        let contrast = self.settings_ui.os_high_contrast.load(Ordering::Relaxed);
        let reduced_changed = self.settings_ui.os_reduce_motion_seen.replace(reduced) != reduced;
        let contrast_changed = self.settings_ui.os_high_contrast_seen.replace(contrast) != contrast;
        reduced_changed || contrast_changed
    }

    /// Test hook: set the cached OS Reduce Motion flag.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn set_os_reduce_motion(&mut self, reduced: bool) {
        self.settings_ui
            .os_reduce_motion
            .store(reduced, Ordering::Relaxed);
        self.settings_ui.os_reduce_motion_seen.set(reduced);
    }

    /// Whether the host reports its High Contrast accessibility setting.
    #[must_use]
    pub fn system_high_contrast(&self) -> bool {
        self.settings_ui.os_high_contrast.load(Ordering::Relaxed)
    }

    /// Test hook: set the cached OS High Contrast flag.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn set_os_high_contrast(&mut self, enabled: bool) {
        self.settings_ui
            .os_high_contrast
            .store(enabled, Ordering::Relaxed);
        self.settings_ui.os_high_contrast_seen.set(enabled);
    }

    /// The interface language preference as chosen in Settings.
    pub fn language_pref(&self) -> Lang {
        self.settings_ui.prefs.lang
    }

    /// The concrete interface language every view and status message uses.
    pub fn lang(&self) -> crate::Language {
        self.settings_ui.prefs.lang.resolve()
    }

    pub fn set_language(&mut self, lang: Lang) {
        self.settings_ui.prefs.lang = lang;
        crate::i18n::set_current(lang.resolve());
        self.relocalize_status();
        self.save_prefs();
    }

    /// Re-render a standing `Ready` or `Indexing` line in the current language; a one-off
    /// message keeps the language it was written in.
    pub(crate) fn relocalize_status(&mut self) {
        match self.status.kind() {
            crate::StatusKind::Ready => self.status = StatusMessage::ready(),
            crate::StatusKind::Indexing => self.status = StatusMessage::indexing(),
            _ => {}
        }
    }

    pub fn set_notify_event(&mut self, event: NotifyEvent, on: bool) {
        match event {
            NotifyEvent::TurnComplete => self.settings_ui.prefs.notify_turn = on,
            NotifyEvent::AgentComplete => self.settings_ui.prefs.notify_agent = on,
            NotifyEvent::ApprovalNeeded => self.settings_ui.prefs.notify_approval = on,
            NotifyEvent::Error => self.settings_ui.prefs.notify_error = on,
            NotifyEvent::BackgroundJob => self.settings_ui.prefs.notify_job = on,
            NotifyEvent::TerminalBell => self.settings_ui.prefs.notify_terminal_bell = on,
        }
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.arg0_notifications_arg1",
            &[
                ("arg0", Arg::Str(&crate::i18n::display_arg(&event.label()))),
                (
                    "arg1",
                    Arg::Str(&crate::i18n::display_arg(&if on {
                        crate::i18n::tr("state.msg.on")
                    } else {
                        crate::i18n::tr("state.msg.off")
                    })),
                ),
            ],
        ));
        self.save_prefs();
    }

    pub fn set_notify_approval(&mut self, on: bool) {
        self.set_notify_event(NotifyEvent::ApprovalNeeded, on);
    }

    pub fn set_notify_error(&mut self, on: bool) {
        self.set_notify_event(NotifyEvent::Error, on);
    }

    pub fn set_notify_job(&mut self, on: bool) {
        self.set_notify_event(NotifyEvent::BackgroundJob, on);
    }

    pub fn set_notify_terminal_bell(&mut self, on: bool) {
        self.set_notify_event(NotifyEvent::TerminalBell, on);
    }

    pub fn set_voice_model_location(&mut self, index: u8) {
        self.settings_ui.prefs.voice_model_location = index.min(1);
        self.save_prefs();
    }

    pub fn set_voice_vocabulary(&mut self, text: &str) {
        self.settings_ui.prefs.voice_vocabulary = text.trim().to_owned();
        self.save_prefs();
    }

    pub fn set_notify_hidden_workspaces(&mut self, on: bool) {
        self.settings_ui.prefs.notify_hidden_workspaces = on;
        self.save_prefs();
    }

    pub fn set_dock_unread(&mut self, on: bool) {
        self.settings_ui.prefs.dock_unread = on;
        self.save_prefs();
    }
    pub fn set_perf_disk_notice(&mut self, on: bool) {
        self.settings_ui.prefs.perf_disk_notice = on;
        self.save_prefs();
    }
    pub fn set_perf_tabs_notice(&mut self, on: bool) {
        self.settings_ui.prefs.perf_tabs_notice = on;
        self.save_prefs();
    }
    pub fn set_perf_history_notice(&mut self, on: bool) {
        self.settings_ui.prefs.perf_history_notice = on;
        self.save_prefs();
    }

    /// Manual do-not-disturb: silences desktop banners and sound, keeps the inbox.
    pub fn set_dnd(&mut self, on: bool) {
        self.settings_ui.prefs.dnd = on;
        self.status = StatusMessage::info(if on {
            crate::i18n::tr("state.msg.do_not_disturb_on")
        } else {
            crate::i18n::tr("state.msg.do_not_disturb_off")
        });
        self.save_prefs();
    }

    pub fn set_quiet_hours(&mut self, on: bool) {
        self.settings_ui.prefs.quiet_hours = on;
        self.status = StatusMessage::info(if on {
            crate::i18n::tr("state.msg.quiet_hours_on")
        } else {
            crate::i18n::tr("state.msg.quiet_hours_off")
        });
        self.save_prefs();
    }

    /// Set both quiet-hours edges, in minutes since local midnight.
    pub fn set_quiet_hours_range(&mut self, start: u16, end: u16) {
        self.settings_ui.prefs.quiet_start = start % 1440;
        self.settings_ui.prefs.quiet_end = end % 1440;
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.quiet_hours_arg0_to_arg1",
            &[
                (
                    "arg0",
                    Arg::Str(&crate::i18n::display_arg(
                        &crate::notify::format_minutes_of_day(self.settings_ui.prefs.quiet_start),
                    )),
                ),
                (
                    "arg1",
                    Arg::Str(&crate::i18n::display_arg(
                        &crate::notify::format_minutes_of_day(self.settings_ui.prefs.quiet_end),
                    )),
                ),
            ],
        ));
        self.save_prefs();
    }

    pub fn set_quiet_start(&mut self, minutes: u16) {
        let end = self.settings_ui.prefs.quiet_end;
        self.set_quiet_hours_range(minutes, end);
    }

    pub fn set_quiet_end(&mut self, minutes: u16) {
        let start = self.settings_ui.prefs.quiet_start;
        self.set_quiet_hours_range(start, minutes);
    }

    /// Move one quiet-hours edge by `delta_minutes`, wrapping around midnight.
    pub fn adjust_quiet_start(&mut self, delta_minutes: i32) {
        let start = self.settings_ui.prefs.quiet_start;
        let end = self.settings_ui.prefs.quiet_end;
        self.set_quiet_hours_range(Self::wrap_day(start, delta_minutes), end);
    }

    pub fn adjust_quiet_end(&mut self, delta_minutes: i32) {
        let start = self.settings_ui.prefs.quiet_start;
        let end = self.settings_ui.prefs.quiet_end;
        self.set_quiet_hours_range(start, Self::wrap_day(end, delta_minutes));
    }

    pub fn set_notify_turn(&mut self, on: bool) {
        self.set_notify_event(NotifyEvent::TurnComplete, on);
    }

    pub fn set_notify_agent(&mut self, on: bool) {
        self.set_notify_event(NotifyEvent::AgentComplete, on);
    }

    fn wrap_day(minutes: u16, delta: i32) -> u16 {
        (i32::from(minutes) + delta).rem_euclid(1440) as u16
    }

    /// Default indent width for files that show none: 0 (language default), 2, 4 or 8.
    pub fn set_indent_width(&mut self, width: u8) {
        if !matches!(width, 0 | 2 | 4 | 8) {
            return;
        }
        self.settings_ui.prefs.indent_width = width;
        self.save_prefs();
        self.status = StatusMessage::info(if width == 0 {
            crate::i18n::text(self.lang(), "state.prefs.indent_auto")
        } else {
            crate::i18n::text_args(
                self.lang(),
                "a11y_i18n.plural.state.prefs.indent_width",
                &[("n", Arg::Usize(usize::from(width)))],
            )
        });
    }

    /// Set the terminal shell; blank restores the account's shell. A path that is not a file is
    /// refused so the next terminal never fails to start.
    pub fn set_terminal_shell(&mut self, shell: &str) {
        let shell = shell.trim();
        if !shell.is_empty() && !Path::new(shell).is_file() {
            self.status = StatusMessage::error(crate::i18n::text_args(
                self.lang(),
                "state.prefs.shell_missing",
                &[("shell", Arg::Str(shell))],
            ));
            return;
        }
        self.settings_ui.prefs.terminal_shell = shell.to_owned();
        self.save_prefs();
        self.status = StatusMessage::info(if shell.is_empty() {
            crate::i18n::text(self.lang(), "state.prefs.shell_default")
        } else {
            crate::i18n::text_args(
                self.lang(),
                "state.prefs.shell_custom",
                &[("shell", Arg::Str(shell))],
            )
        });
    }

    /// Start a terminal session in the workspace with the preferred shell (the account's when
    /// none is set).
    pub(crate) fn spawn_configured_shell(
        &self,
        rows: u16,
        cols: u16,
    ) -> Result<TerminalSession, String> {
        let config = self.settings_ui.prefs.terminal_config();
        let custom = self.settings_ui.prefs.terminal_shell.trim();
        let pane_key = self.terminal_pane_key();
        let mut hook_env = self.agent_status.hook_env(&pane_key);
        let plugin_shell = self
            .plugin_host
            .terminal_override
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(shell) = &plugin_shell {
            hook_env.extend(shell.env.iter().cloned());
        }
        let cwd = plugin_shell
            .as_ref()
            .and_then(|shell| shell.cwd.as_deref())
            .unwrap_or(&self.cwd);
        if self.pane_prefs().terminal_save_history {
            hook_env.extend(workspace_history_env(&self.data_dir, cwd));
        }
        let env: Vec<(&str, &str)> = hook_env
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        if let Some(program) = plugin_shell
            .as_ref()
            .and_then(|shell| shell.program.as_deref())
        {
            let args: Vec<&str> = plugin_shell
                .as_ref()
                .map(|shell| shell.args.iter().map(String::as_str).collect())
                .unwrap_or_default();
            let run = Program {
                cwd,
                program,
                args: &args,
                env: &env,
                rows,
                cols,
            };
            return self.spawn_program_session(&run, false, config);
        }
        if custom.is_empty() {
            return self.spawn_shell_session(cwd, (rows, cols), &env, config);
        }
        let args: &[&str] = if cfg!(target_os = "macos") {
            &["-l"]
        } else {
            &[]
        };
        let run = Program {
            cwd,
            program: custom,
            args,
            env: &env,
            rows,
            cols,
        };
        self.spawn_program_session(&run, false, config)
    }

    /// Push the palette and history length onto running shells so a preference change shows
    /// immediately without restarting them.
    pub(crate) fn apply_terminal_preferences(&mut self) {
        let config = self.settings_ui.prefs.terminal_config();
        let colors = self.terminal_colors();
        let (predict, style) = self.terminal_prediction();
        let push = |session: &mut TerminalSession| {
            session.set_colors(colors);
            if let Some(rows) = config.scrollback {
                session.set_scrollback(rows);
            }
            session.set_prediction(predict, style);
        };
        if let Some(session) = self.term.session.as_mut() {
            push(session);
        }
        for tab in &mut self.term.tabs {
            if let Some(session) = tab.session.as_mut() {
                push(session);
            }
        }
        for pane in self.term_panes.values_mut() {
            if let Some(session) = pane.session.as_mut() {
                push(session);
            }
            for tab in &mut pane.tabs {
                if let Some(session) = tab.session.as_mut() {
                    push(session);
                }
            }
        }
    }

    /// When and how remote terminals draw typed text before the host echoes it.
    pub(crate) fn terminal_prediction(
        &self,
    ) -> (
        lumen_terminal::terminal::PredictMode,
        lumen_terminal::terminal::PredictStyle,
    ) {
        let prefs = self.pane_prefs();
        (
            lumen_terminal::terminal::PredictMode::from_index(prefs.terminal_predict_remote),
            lumen_terminal::terminal::PredictStyle::from_index(prefs.terminal_predicted_style),
        )
    }
}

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
        assert_eq!(prefs.terminal_font_size(), 13.0);
        assert!(prefs.word_wrap());
        assert_eq!(prefs.terminal_scrollback(), 5_000);
        assert!(prefs.notify_sound);

        state.set_density(Density::Compact);
        state.set_editor_font_size(15.5);
        state.set_terminal_font_size(15.0);
        state.set_word_wrap(false);
        state.set_terminal_scrollback(20_000);
        state.set_notify_sound(false);
        drop(state);
        let loaded = Prefs::load(&dir);
        assert_eq!(loaded.density, Density::Compact);
        assert_eq!(loaded.editor_font_size, 15.5);
        assert_eq!(loaded.terminal_font_size, 15.0);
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
