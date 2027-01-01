use crate::geometry::Color;

/// Semantic colours of one appearance (dark or light); see [`Theme::dark`] and [`Theme::light`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub dark: bool,
    pub bg: Color,
    pub surface: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub knob: Color,
    pub control_off: Color,
    pub ring: Color,
}

impl Theme {
    /// The dark palette. The app's token tests keep these equal to its tokens
    /// (`docs/design/colour.md`).
    #[must_use]
    pub const fn dark() -> Self {
        Self {
            dark: true,
            bg: Color::rgb(0x0a, 0x0a, 0x0d),
            surface: Color::rgb(0x17, 0x17, 0x1a),
            border: Color::rgba(0xf0, 0xf0, 0xf4, 20),
            text: Color::rgb(0xf0, 0xf0, 0xf4),
            muted: Color::rgb(0xb4, 0xb4, 0xb8),
            accent: Color::rgb(0x30, 0x30, 0x33),
            knob: Color::rgb(0xf0, 0xf0, 0xf4),
            control_off: Color::rgb(0x7a, 0x7a, 0x7e),
            ring: Color::rgb(0xe6, 0xe6, 0xe6),
        }
    }

    /// The light palette.
    #[must_use]
    pub const fn light() -> Self {
        Self {
            dark: false,
            bg: Color::rgb(0xff, 0xff, 0xff),
            surface: Color::rgb(0xff, 0xff, 0xff),
            border: Color::rgba(0x11, 0x11, 0x14, 26),
            text: Color::rgb(0x11, 0x11, 0x14),
            muted: Color::rgb(0x53, 0x53, 0x57),
            accent: Color::rgb(0x30, 0x30, 0x30),
            knob: Color::rgb(0xff, 0xff, 0xff),
            control_off: Color::rgb(0x82, 0x82, 0x86),
            ring: Color::rgb(0x30, 0x30, 0x30),
        }
    }
}

/// Font sizes of the type scale, in logical px.
pub mod type_ {
    /// Page and dialog titles.
    pub const TITLE: f32 = 28.0;
    /// Running text and controls.
    pub const BODY: f32 = 14.0;
}

/// Design tokens derived from the theme.
pub mod tok {
    use super::{Color, Theme};

    /// The palette for the dark or light appearance.
    #[must_use]
    pub const fn theme(dark: bool) -> Theme {
        if dark { Theme::dark() } else { Theme::light() }
    }

    /// Accent colour number `index` (wraps around the four-colour set).
    #[must_use]
    pub const fn accent(index: usize, dark: bool) -> Color {
        const DARK: [Color; 4] = [
            Color::rgb(94, 234, 212),
            Color::rgb(96, 165, 250),
            Color::rgb(192, 132, 252),
            Color::rgb(250, 204, 21),
        ];
        const LIGHT: [Color; 4] = [
            Color::rgb(13, 148, 136),
            Color::rgb(37, 99, 235),
            Color::rgb(124, 58, 237),
            Color::rgb(202, 138, 4),
        ];
        if dark {
            DARK[index % DARK.len()]
        } else {
            LIGHT[index % LIGHT.len()]
        }
    }
}
