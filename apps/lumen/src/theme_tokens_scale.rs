//! Geometry, elevation, material and state tokens: the scales every surface draws from.

use lumen_framework::{Color, Shadow, ShadowLayer};

use super::{fg_u8, is_dark, tokens};

// Sizes come from the one scale every surface shares (`docs/design/scale.md`).
pub(crate) use lumen_framework::scale::{
    HAIRLINE,
    SPACE_2XL, SPACE_2XS, SPACE_3XL, SPACE_4XL, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS,
};

/// Opacity of a disabled control's ink and fills.
const DISABLED_ALPHA: f32 = 0.5;

/// `color` at the disabled opacity.
pub(crate) fn disabled(color: Color) -> Color {
    Color::rgba(
        color.r,
        color.g,
        color.b,
        (f32::from(color.a) * DISABLED_ALPHA) as u8,
    )
}

/// Foreground wash of a hovered row. The runtime adds its own press and hover tint on top.
pub(crate) fn state_hover() -> Color {
    fg_u8(8)
}

/// Fill of a selected row or option.
pub(crate) fn state_selected() -> Color {
    tokens().selected
}

/// Width of the focus ring drawn around a text field.
pub(crate) const FOCUS_RING_W: f32 = 3.0;

/// The ring around a focused field. Opaque, so that it keeps 3:1 against what is on both sides.
pub(crate) fn focus_ring() -> Color {
    tokens().ring
}

/// A soft drop layer under a floating panel: offset, blur and the alpha of each theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DropShadow {
    pub dy: f32,
    pub blur: f32,
    pub dark_alpha: f32,
    pub light_alpha: f32,
}

/// How far a surface stands off what is behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Elevation {
    /// Cards and outline controls.
    Card,
    /// Bars, drawers and toasts resting on a pane.
    Raised,
    /// Menus, popovers and inline bars.
    Popover,
    /// Detached panels and sheets.
    Floating,
    /// Modal dialogs.
    Dialog,
}

impl Elevation {
    /// The drop layer of a level that paints as a separate element (`None`: element shadow only).
    pub(crate) const fn drop_layer(self) -> Option<DropShadow> {
        match self {
            Self::Popover => Some(DropShadow {
                dy: 12.0,
                blur: 32.0,
                dark_alpha: 0.45,
                light_alpha: 0.10,
            }),
            Self::Floating => Some(DropShadow {
                dy: 12.0,
                blur: 32.0,
                dark_alpha: 0.55,
                light_alpha: 0.20,
            }),
            Self::Card | Self::Raised | Self::Dialog => None,
        }
    }

    /// The element shadow of this level in the active theme.
    pub(crate) fn shadow(self) -> Shadow {
        if let Some(layer) = self.drop_layer() {
            let alpha = if is_dark() {
                layer.dark_alpha
            } else {
                layer.light_alpha
            };
            let alpha = (alpha * 255.0).round() as u8;
            return Shadow::one(ShadowLayer::new(
                0.0,
                layer.dy,
                layer.blur,
                0.0,
                Color::rgba(0, 0, 0, alpha),
            ));
        }
        match self {
            Self::Raised => Shadow::sm(),
            Self::Dialog => Shadow::dialog(is_dark()),
            _ => Shadow::xs(),
        }
    }
}

/// What an overlay is made of. Scrims are the only translucent materials: the renderer blurs
/// just the window backdrop, never live content, so popovers and sheets stay opaque to keep
/// text behind them from showing through. The window chrome is the one blurred material
/// (`view/glass.rs`), and High Contrast or Reduce Transparency turn it off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Material {
    /// Dim behind a modal dialog.
    ModalScrim,
    /// Dim behind a side sheet or drawer.
    SheetScrim,
    /// Click-away layer behind a menu.
    MenuScrim,
    /// Menu and popover surface.
    Popover,
    /// Dialog and sheet surface.
    Sheet,
}

impl Material {
    /// Opacity of the fill, out of 255.
    pub(crate) const fn alpha(self) -> u8 {
        match self {
            Self::ModalScrim => 140,
            Self::SheetScrim => 96,
            Self::MenuScrim => 12,
            Self::Popover | Self::Sheet => 255,
        }
    }

    /// The fill in the active theme.
    pub(crate) fn fill(self) -> Color {
        match self {
            Self::Popover | Self::Sheet => tokens().surface_raised,
            _ => Color::rgba(0, 0, 0, self.alpha()),
        }
    }
}
