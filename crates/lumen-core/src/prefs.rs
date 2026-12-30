//! Editor and terminal preference values shared by the settings, the editor and the import of
//! other editors' settings.

use serde::{Deserialize, Serialize};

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
