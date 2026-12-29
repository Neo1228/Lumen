//! Preference enums and the ranges of numeric preferences.

use super::*;

/// Text size defaults and bounds, in pixels.
pub const EDITOR_FONT_DEFAULT: f32 = 13.0;

pub const EDITOR_FONT_MIN: f32 = 9.0;

pub const EDITOR_FONT_MAX: f32 = 24.0;

pub(super) const EDITOR_FONT_STEP: f32 = 1.0;

pub const TERMINAL_FONT_DEFAULT: f32 = 13.0;

pub const TERMINAL_FONT_MIN: f32 = 9.0;

pub const TERMINAL_FONT_MAX: f32 = 24.0;

pub(super) const TERMINAL_FONT_STEP: f32 = 0.5;

/// Terminal line height as a multiple of the font size, and its bounds/step.
pub const TERMINAL_LINE_HEIGHT_DEFAULT: f32 = 1.36;

pub const TERMINAL_LINE_HEIGHT_MIN: f32 = 1.0;

pub const TERMINAL_LINE_HEIGHT_MAX: f32 = 2.4;

pub(super) const TERMINAL_LINE_HEIGHT_STEP: f32 = 0.05;

/// Scrollback choices offered in Settings, and the hard clamp for a stored value.
pub const TERMINAL_SCROLLBACK_CHOICES: [u32; 4] = [5_000, 10_000, 25_000, 50_000];

pub(super) const TERMINAL_SCROLLBACK_MIN: u32 = 1_000;

pub(super) const TERMINAL_SCROLLBACK_MAX: u32 = 50_000;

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
pub(super) const LIGATURE_FAMILIES: [&str; 5] = [
    "JetBrains Mono",
    "Fira Code",
    "Cascadia Mono",
    "Victor Mono",
    "Iosevka",
];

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
