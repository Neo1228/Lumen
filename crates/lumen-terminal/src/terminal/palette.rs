//! Named terminal colour schemes.
//!
//! A palette sets the default foreground and background plus the sixteen ANSI colours that
//! programs address with SGR 30–37/90–97 and 40–47/100–107. Truecolor and 256-colour cube
//! entries stay absolute. Six palettes ship in code; the chosen one lives in preferences.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::cells::{DefaultColors, Rgb8};

/// Resolved terminal colours: the default foreground/background plus the sixteen ANSI slots.
/// Copied into the session so a custom imported scheme can be applied at runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalColors {
    pub foreground: Rgb8,
    pub background: Rgb8,
    pub ansi: [Rgb8; 16],
}

impl Default for TerminalColors {
    fn default() -> Self {
        TerminalPalette::Midnight.colors()
    }
}

/// A named terminal colour scheme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TerminalPalette {
    /// The default dark slate terminal.
    #[default]
    Midnight,
    /// A bright light terminal.
    Paper,
    /// Cool pine greens.
    Tundra,
    /// Warm amber browns.
    Ember,
    /// Neutral blue-greys.
    Slate,
    /// Deep violet.
    Orchid,
}

impl TerminalPalette {
    /// Every palette in Settings order.
    pub const ALL: [Self; 6] = [
        Self::Midnight,
        Self::Paper,
        Self::Tundra,
        Self::Ember,
        Self::Slate,
        Self::Orchid,
    ];

    /// Stable id stored in preferences and tests.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Midnight => "midnight",
            Self::Paper => "paper",
            Self::Tundra => "tundra",
            Self::Ember => "ember",
            Self::Slate => "slate",
            Self::Orchid => "orchid",
        }
    }

    /// Name shown in Settings.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Midnight => "Midnight",
            Self::Paper => "Paper",
            Self::Tundra => "Tundra",
            Self::Ember => "Ember",
            Self::Slate => "Slate",
            Self::Orchid => "Orchid",
        }
    }

    /// Look up a palette by its stable id.
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|palette| palette.id() == id)
    }

    /// All colours of this scheme, for a session or a snapshot.
    pub const fn colors(self) -> TerminalColors {
        let (foreground, background) = self.chrome();
        TerminalColors {
            foreground,
            background,
            ansi: self.ansi(),
        }
    }

    /// Default foreground and background, answered to OSC 10/11 and painted behind cells.
    pub const fn default_colors(self) -> DefaultColors {
        let (foreground, background) = self.chrome();
        DefaultColors {
            foreground,
            background,
        }
    }

    /// The first sixteen indexed colours (black, red, green, yellow, blue, magenta, cyan,
    /// white, then their bright variants).
    pub const fn ansi(self) -> [Rgb8; 16] {
        match self {
            Self::Midnight => [
                (0x1d, 0x20, 0x27),
                (0xcc, 0x66, 0x66),
                (0xb5, 0xbd, 0x68),
                (0xf0, 0xc6, 0x74),
                (0x81, 0xa2, 0xbe),
                (0xb2, 0x94, 0xbb),
                (0x8a, 0xbe, 0xb7),
                (0xc5, 0xc8, 0xc6),
                (0x4b, 0x52, 0x60),
                (0xff, 0x33, 0x34),
                (0xb9, 0xca, 0x4a),
                (0xe7, 0xc5, 0x47),
                (0x7a, 0xa6, 0xda),
                (0xc3, 0x97, 0xd8),
                (0x70, 0xc0, 0xb1),
                (0xea, 0xea, 0xea),
            ],
            Self::Paper => [
                (0x2e, 0x34, 0x34),
                (0xc9, 0x1a, 0x1a),
                (0x2f, 0x7d, 0x32),
                (0xb2, 0x6b, 0x00),
                (0x15, 0x65, 0xc0),
                (0x8e, 0x24, 0xaa),
                (0x00, 0x83, 0x8f),
                (0xb8, 0xbd, 0xbd),
                (0x55, 0x5b, 0x5b),
                (0xe0, 0x3a, 0x3a),
                (0x43, 0x9d, 0x49),
                (0xcc, 0x8a, 0x00),
                (0x2b, 0x80, 0xe0),
                (0xa8, 0x4a, 0xc5),
                (0x00, 0x9a, 0xa8),
                (0xff, 0xff, 0xff),
            ],
            Self::Tundra => [
                (0x16, 0x24, 0x20),
                (0xd8, 0x6a, 0x6a),
                (0x8f, 0xc0, 0x6a),
                (0xd8, 0xc0, 0x6a),
                (0x6a, 0xa8, 0xb8),
                (0xb8, 0x8f, 0xc0),
                (0x6a, 0xc0, 0xa8),
                (0xc8, 0xd8, 0xcf),
                (0x45, 0x5c, 0x54),
                (0xf0, 0x8a, 0x8a),
                (0xa8, 0xd8, 0x82),
                (0xf0, 0xd8, 0x82),
                (0x82, 0xc0, 0xd0),
                (0xd0, 0xa8, 0xd8),
                (0x82, 0xd8, 0xc0),
                (0xee, 0xf7, 0xf1),
            ],
            Self::Ember => [
                (0x2a, 0x1c, 0x16),
                (0xd8, 0x6a, 0x4a),
                (0x9c, 0xb8, 0x5c),
                (0xe0, 0xb0, 0x5c),
                (0x7a, 0x9c, 0xb8),
                (0xc0, 0x86, 0xa8),
                (0x7c, 0xb8, 0xa8),
                (0xe0, 0xd0, 0xc0),
                (0x6a, 0x50, 0x42),
                (0xf0, 0x86, 0x66),
                (0xb8, 0xd4, 0x78),
                (0xf5, 0xc8, 0x78),
                (0x96, 0xb8, 0xd4),
                (0xd8, 0xa2, 0xc4),
                (0x98, 0xd4, 0xc4),
                (0xff, 0xf2, 0xe6),
            ],
            Self::Slate => [
                (0x1f, 0x29, 0x33),
                (0xc9, 0x6b, 0x6b),
                (0x8f, 0xb8, 0x6b),
                (0xd4, 0xb8, 0x6b),
                (0x6b, 0x9c, 0xc9),
                (0xb0, 0x8f, 0xc9),
                (0x6b, 0xb8, 0xc9),
                (0xcf, 0xd8, 0xe0),
                (0x52, 0x61, 0x70),
                (0xe8, 0x86, 0x86),
                (0xa8, 0xd4, 0x86),
                (0xf0, 0xd4, 0x86),
                (0x86, 0xb8, 0xe8),
                (0xc9, 0xa8, 0xe8),
                (0x86, 0xd4, 0xe8),
                (0xf5, 0xf8, 0xfa),
            ],
            Self::Orchid => [
                (0x1e, 0x16, 0x2a),
                (0xe0, 0x6c, 0x9c),
                (0x8f, 0xc9, 0x8f),
                (0xe6, 0xc0, 0x7a),
                (0x8a, 0x8f, 0xe0),
                (0xd0, 0x8f, 0xd8),
                (0x7c, 0xc9, 0xc9),
                (0xd8, 0xd0, 0xe8),
                (0x5a, 0x4a, 0x70),
                (0xff, 0x8a, 0xb8),
                (0xa8, 0xe0, 0xa8),
                (0xff, 0xd8, 0x94),
                (0xa8, 0xac, 0xff),
                (0xe8, 0xa8, 0xf0),
                (0x98, 0xe0, 0xe0),
                (0xf4, 0xec, 0xff),
            ],
        }
    }

    const fn chrome(self) -> (Rgb8, Rgb8) {
        match self {
            Self::Midnight => ((0xff, 0xff, 0xff), (0x28, 0x2c, 0x34)),
            Self::Paper => ((0x2e, 0x34, 0x34), (0xff, 0xff, 0xff)),
            Self::Tundra => ((0xe6, 0xf0, 0xe6), (0x18, 0x28, 0x23)),
            Self::Ember => ((0xf5, 0xe6, 0xd8), (0x2a, 0x1f, 0x1a)),
            Self::Slate => ((0xe4, 0xe7, 0xeb), (0x1f, 0x29, 0x33)),
            Self::Orchid => ((0xf4, 0xec, 0xff), (0x24, 0x1b, 0x2f)),
        }
    }

    /// Whether the palette has a light background (used for contrast choices in the UI).
    pub const fn is_light(self) -> bool {
        matches!(self, Self::Paper)
    }
}

impl fmt::Display for TerminalPalette {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}
