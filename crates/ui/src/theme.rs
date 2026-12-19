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
    /// The dark palette.
    #[must_use]
    pub const fn dark() -> Self {
        Self {
            dark: true,
            bg: Color::rgb(10, 10, 10),
            surface: Color::rgb(23, 23, 23),
            border: Color::rgba(255, 255, 255, 18),
            text: Color::rgb(240, 240, 240),
            muted: Color::rgb(172, 172, 172),
            accent: Color::rgb(64, 64, 64),
            knob: Color::rgb(240, 240, 240),
            control_off: Color::rgb(38, 38, 38),
            ring: Color::rgb(115, 115, 115),
        }
    }

    /// The light palette.
    #[must_use]
    pub const fn light() -> Self {
        Self {
            dark: false,
            bg: Color::rgb(255, 255, 255),
            surface: Color::rgb(255, 255, 255),
            border: Color::rgb(229, 229, 229),
            text: Color::rgb(10, 10, 10),
            muted: Color::rgb(105, 105, 105),
            accent: Color::rgb(23, 23, 23),
            knob: Color::rgb(255, 255, 255),
            control_off: Color::rgb(229, 229, 229),
            ring: Color::rgb(161, 161, 161),
        }
    }
}

/// Font sizes of the type scale, in logical px.
pub mod type_ {
    /// Page and dialog titles.
    pub const TITLE: f32 = 28.0;
    /// Running text and controls.
    pub const BODY: f32 = 14.0;
    /// Captions and secondary labels.
    pub const CAPTION: f32 = 11.0;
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
