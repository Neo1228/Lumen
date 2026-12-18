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
            bg: Color::rgb(13, 17, 28),
            surface: Color::rgb(22, 29, 48),
            border: Color::rgb(43, 57, 84),
            text: Color::rgb(237, 242, 250),
            muted: Color::rgb(145, 160, 186),
            accent: Color::rgb(94, 234, 212),
            knob: Color::rgb(247, 250, 252),
            control_off: Color::rgb(51, 65, 92),
            ring: Color::rgb(161, 161, 161),
        }
    }

    /// The light palette.
    #[must_use]
    pub const fn light() -> Self {
        Self {
            dark: false,
            bg: Color::rgb(246, 248, 252),
            surface: Color::rgb(255, 255, 255),
            border: Color::rgb(209, 217, 231),
            text: Color::rgb(17, 24, 39),
            muted: Color::rgb(100, 116, 139),
            accent: Color::rgb(37, 99, 235),
            knob: Color::rgb(255, 255, 255),
            control_off: Color::rgb(203, 213, 225),
            ring: Color::rgb(115, 115, 115),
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
