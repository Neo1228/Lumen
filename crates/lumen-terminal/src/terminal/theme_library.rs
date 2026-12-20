//! Bundled terminal colour schemes available in Settings (browsable library).
//!
//! Each scheme stores its background, foreground and eight normal ANSI colours as
//! `0xRRGGBB` data; the eight bright slots derive by mixing 25% toward white.

use super::cells::{DefaultColors, Rgb8};
use super::palette::TerminalColors;

/// One bundled scheme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BundledScheme {
    pub id: &'static str,
    pub label: &'static str,
    pub dark: bool,
    pub foreground: (u8, u8, u8),
    pub background: (u8, u8, u8),
    /// Eight normal ANSI colours in slot order.
    pub normal: [(u8, u8, u8); 8],
}

const fn rgb(value: u32) -> (u8, u8, u8) {
    (
        ((value >> 16) & 0xff) as u8,
        ((value >> 8) & 0xff) as u8,
        (value & 0xff) as u8,
    )
}

const fn sc(
    id: &'static str,
    label: &'static str,
    dark: bool,
    fg: u32,
    bg: u32,
    ansi: [u32; 8],
) -> BundledScheme {
    BundledScheme {
        id,
        label,
        dark,
        foreground: rgb(fg),
        background: rgb(bg),
        normal: [
            rgb(ansi[0]),
            rgb(ansi[1]),
            rgb(ansi[2]),
            rgb(ansi[3]),
            rgb(ansi[4]),
            rgb(ansi[5]),
            rgb(ansi[6]),
            rgb(ansi[7]),
        ],
    }
}

/// Every bundled scheme, in library order.
#[must_use]
pub fn schemes() -> &'static [BundledScheme] {
    &LIBRARY
}

/// Find a bundled scheme by its stable id.
#[must_use]
pub fn find(id: &str) -> Option<&'static BundledScheme> {
    LIBRARY.iter().find(|scheme| scheme.id == id)
}

fn brighten(color: (u8, u8, u8)) -> (u8, u8, u8) {
    let channel = |value: u8| (u16::from(value) + (255 - u16::from(value)) * 25 / 100) as u8;
    (channel(color.0), channel(color.1), channel(color.2))
}

impl BundledScheme {
    /// Sixteen ANSI colours: the eight normal slots, then their brighter variants.
    #[must_use]
    pub fn ansi(&self) -> [Rgb8; 16] {
        let mut out: [Rgb8; 16] = [(0, 0, 0); 16];
        for (index, color) in self.normal.iter().enumerate() {
            out[index] = *color;
            out[index + 8] = brighten(*color);
        }
        out
    }

    /// Resolved colours for a terminal session.
    #[must_use]
    pub fn colors(&self) -> TerminalColors {
        TerminalColors {
            foreground: self.foreground,
            background: self.background,
            ansi: self.ansi(),
        }
    }

    /// Default foreground/background for OSC 10/11 answers.
    #[must_use]
    pub const fn default_colors(&self) -> DefaultColors {
        DefaultColors {
            foreground: self.foreground,
            background: self.background,
        }
    }
}

const LIBRARY: [BundledScheme; 30] = [
    sc(
        "midnight-breeze",
        "Midnight Breeze",
        true,
        0xd8dde6,
        0x141a24,
        [
            0x10151d, 0xd06666, 0x8fbf7a, 0xe0c06a, 0x7aa6da, 0xb694c4, 0x6fc0d0, 0xc7ccd6,
        ],
    ),
    sc(
        "paper-daylight",
        "Paper Daylight",
        false,
        0x2b3138,
        0xf7f5ef,
        [
            0x2e3338, 0xc0392b, 0x2f8f4e, 0xb8860b, 0x2563a8, 0x8e44ad, 0x0e8a8a, 0x7a828b,
        ],
    ),
    sc(
        "forest-pine",
        "Forest Pine",
        true,
        0xdce8dc,
        0x0f1d16,
        [
            0x13251b, 0xd16969, 0x6fcf7f, 0xe3c36b, 0x5fa8d3, 0xb48ead, 0x62c4b8, 0xc7d3c7,
        ],
    ),
    sc(
        "amber-dusk",
        "Amber Dusk",
        true,
        0xf1e3c8,
        0x231a10,
        [
            0x2c2115, 0xe07a5f, 0xa3b565, 0xe8b04b, 0x6b9ac4, 0xc58bb0, 0x7fbfa8, 0xe9dcc6,
        ],
    ),
    sc(
        "slate-grey",
        "Slate Grey",
        true,
        0xcfd5dd,
        0x1b1f24,
        [
            0x22272e, 0xc96565, 0x8ab26c, 0xd6b25e, 0x6f9bd1, 0xa98bc4, 0x5fb3b3, 0xc3c9d1,
        ],
    ),
    sc(
        "orchid-night",
        "Orchid Night",
        true,
        0xeadcf5,
        0x1a1226,
        [
            0x241833, 0xd667a8, 0x8fc97a, 0xe6c76a, 0x8b95e8, 0xc58df0, 0x6cc5d9, 0xd9cdea,
        ],
    ),
    sc(
        "ocean-depth",
        "Ocean Depth",
        true,
        0xd6e6f2,
        0x08192b,
        [
            0x0d2238, 0xe06c75, 0x8ec07c, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xcfd9e3,
        ],
    ),
    sc(
        "solar-sand",
        "Solar Sand",
        false,
        0x3a3327,
        0xf4ecd8,
        [
            0x453c2d, 0xc14b3a, 0x4f8a3d, 0xb58900, 0x268bd2, 0x9b59b6, 0x2a9d8f, 0x8a8170,
        ],
    ),
    sc(
        "monochrome-ink",
        "Monochrome Ink",
        true,
        0xe0e0e0,
        0x111111,
        [
            0x1e1e1e, 0xd95f5f, 0x8fb86e, 0xd9b75a, 0x7a9fd6, 0xb392cf, 0x6fb5b5, 0xd0d0d0,
        ],
    ),
    sc(
        "cherry-cola",
        "Cherry Cola",
        true,
        0xf2dfe3,
        0x1d0f13,
        [
            0x2a151b, 0xef5f7a, 0x8fbf73, 0xe8c15f, 0x7f9fe0, 0xd07fbf, 0x63bfc1, 0xe6d2d7,
        ],
    ),
    sc(
        "mint-cream",
        "Mint Cream",
        false,
        0x254038,
        0xf1faf4,
        [
            0x2f4f44, 0xc2474b, 0x2e8b57, 0xa67c00, 0x3a72b0, 0x8d5aa8, 0x0b8a80, 0x7fa196,
        ],
    ),
    sc(
        "lavender-haze",
        "Lavender Haze",
        false,
        0x332c40,
        0xf5f1fa,
        [
            0x3f364d, 0xc04061, 0x4b8b3b, 0xa37a00, 0x4f6fc4, 0x9a54b8, 0x1d8a8a, 0x857b94,
        ],
    ),
    sc(
        "graphite-night",
        "Graphite Night",
        true,
        0xcfcfcf,
        0x161616,
        [
            0x222222, 0xd66a6a, 0x8db86d, 0xd4b35f, 0x7098d0, 0xad8bc7, 0x63b3b3, 0xc5c5c5,
        ],
    ),
    sc(
        "sunset-clay",
        "Sunset Clay",
        true,
        0xf3e0d6,
        0x241512,
        [
            0x2f1c18, 0xe8685a, 0x9fbf6c, 0xe6b352, 0x7d9bc9, 0xc08ab4, 0x6dbfae, 0xead5cb,
        ],
    ),
    sc(
        "arctic-frost",
        "Arctic Frost",
        false,
        0x26323d,
        0xeef6fb,
        [
            0x303e4b, 0xc5373c, 0x2c8a4b, 0x9a7a00, 0x2767b0, 0x7f4fa8, 0x0e7f8f, 0x6d7f8c,
        ],
    ),
    sc(
        "emerald-grove",
        "Emerald Grove",
        true,
        0xd4ead8,
        0x0c1f17,
        [
            0x112a20, 0xd46a6a, 0x5fd68f, 0xdcc468, 0x5fb0d8, 0xb48fd6, 0x62d4c4, 0xc3ddc8,
        ],
    ),
    sc(
        "royal-indigo",
        "Royal Indigo",
        true,
        0xe0def7,
        0x101226,
        [
            0x191c38, 0xe56b8a, 0x7fcf95, 0xe6c96a, 0x7b8df0, 0xc58ff0, 0x6cc9e0, 0xd6d5ee,
        ],
    ),
    sc(
        "rust-copper",
        "Rust Copper",
        true,
        0xead9cc,
        0x1f130d,
        [
            0x2b1b13, 0xe07850, 0xa0bd62, 0xe3b052, 0x6f96c9, 0xbd85b8, 0x6cbcae, 0xe2d2c5,
        ],
    ),
    sc(
        "nordic-fjord",
        "Nordic Fjord",
        true,
        0xd8dee9,
        0x242933,
        [
            0x2e3440, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x88c0d0, 0xe5e9f0,
        ],
    ),
    sc(
        "sepia-page",
        "Sepia Page",
        false,
        0x43362a,
        0xf0e6d2,
        [
            0x4d3f32, 0xb04a35, 0x4f7f3f, 0xa57c1b, 0x3c6a9e, 0x8a5a9e, 0x2f7f7a, 0x8e8170,
        ],
    ),
    sc(
        "neon-terminal",
        "Neon Terminal",
        true,
        0xe6f7ff,
        0x080b17,
        [
            0x101528, 0xff4d6d, 0x4dff88, 0xffe14d, 0x4da6ff, 0xd17bff, 0x4df2ff, 0xd8e6ee,
        ],
    ),
    sc(
        "desert-cactus",
        "Desert Cactus",
        true,
        0xe8dfc9,
        0x1c1912,
        [
            0x282318, 0xd9825b, 0xa3b86c, 0xe0c060, 0x6f9fc9, 0xb98db6, 0x64b5a0, 0xdcd5c4,
        ],
    ),
    sc(
        "twilight-rose",
        "Twilight Rose",
        true,
        0xf5dbe4,
        0x1d1017,
        [
            0x291720, 0xe96b8f, 0x94c47a, 0xe8c26a, 0x8f9fe3, 0xd185d8, 0x68bcc9, 0xe6d0d9,
        ],
    ),
    sc(
        "sea-foam",
        "Sea Foam",
        true,
        0xd3f0e7,
        0x0d1f1c,
        [
            0x142b27, 0xe06c75, 0x7ad6a3, 0xe2cc74, 0x68b0e0, 0xb08ad6, 0x61d6cf, 0xc9e6df,
        ],
    ),
    sc(
        "coal-mine",
        "Coal Mine",
        true,
        0xd0d0d0,
        0x0a0a0a,
        [
            0x161616, 0xd65a5a, 0x86b862, 0xd4b155, 0x6c91c9, 0xa684c0, 0x5dacac, 0xc2c2c2,
        ],
    ),
    sc(
        "sky-pastel",
        "Sky Pastel",
        false,
        0x283747,
        0xeef7ff,
        [
            0x31465a, 0xc94f58, 0x378a55, 0xa88512, 0x2f70c2, 0x8758b5, 0x158896, 0x7c8fa1,
        ],
    ),
    sc(
        "autumn-maple",
        "Autumn Maple",
        true,
        0xf2e4d2,
        0x21140c,
        [
            0x2e1d12, 0xe06a4a, 0xa9b35a, 0xe8b34a, 0x6e92c4, 0xbd86b0, 0x66b8a6, 0xeadbca,
        ],
    ),
    sc(
        "blueberry-night",
        "Blueberry Night",
        true,
        0xdce0f5,
        0x0e1026,
        [
            0x161a38, 0xe26b87, 0x84c98f, 0xdfca6c, 0x7f92f0, 0xbf95e6, 0x6cc4dc, 0xd3d7ee,
        ],
    ),
    sc(
        "ivory-ledger",
        "Ivory Ledger",
        false,
        0x37312a,
        0xfbf8f1,
        [
            0x443c33, 0xb23a3a, 0x3f7f47, 0x9b7710, 0x2f60a5, 0x7d4f9e, 0x167c85, 0x85796a,
        ],
    ),
    sc(
        "volcano-ash",
        "Volcano Ash",
        true,
        0xe6dcd6,
        0x161211,
        [
            0x241d1b, 0xe3604a, 0x8fbd6b, 0xdeb55c, 0x7098cf, 0xb48bc2, 0x66b8b0, 0xd7cdc7,
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_has_thirty_unique_valid_schemes() {
        let all = schemes();
        assert_eq!(all.len(), 30);
        let mut ids: Vec<&str> = all.iter().map(|s| s.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 30, "ids are unique");
        assert!(all.iter().any(|s| s.dark));
        assert!(all.iter().any(|s| !s.dark));
        for scheme in all {
            assert!(scheme.foreground != scheme.background, "{}", scheme.id);
            let colors = scheme.colors();
            assert_eq!(colors.ansi.len(), 16);
            assert!(colors.ansi.iter().any(|c| *c != (0, 0, 0)), "{}", scheme.id);
        }
        assert_eq!(
            find("midnight-breeze").map(|s| s.label),
            Some("Midnight Breeze")
        );
    }
}
