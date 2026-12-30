//! The notification sounds the user can pick.

use serde::{Deserialize, Serialize};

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
