//! Hit targets and input regions.

use super::*;

/// Resolved topmost hit target information for a pointer position.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct HitInfo {
    pub key: Option<String>,
    pub rect: Rect,
    pub press: bool,
    pub focusable: bool,
    pub role: Option<String>,
}

impl HitInfo {
    /// Information about an inert target covering `rect`.
    #[must_use]
    pub fn new(rect: Rect) -> Self {
        Self {
            rect,
            ..Self::default()
        }
    }

    /// The element key.
    #[must_use]
    pub fn with_key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// The accessibility role.
    #[must_use]
    pub fn with_role(mut self, role: impl Into<String>) -> Self {
        self.role = Some(role.into());
        self
    }
}

/// One pointer/focus target of the scene. Build one with [`HitTarget::new`].
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct HitTarget {
    pub key: Option<Arc<str>>,
    /// Element rect after ancestor clips (what the pointer can reach).
    pub rect: Rect,
    /// The element's own unclipped rect (hover/focus overlays paint it).
    pub shape: Rect,
    /// The element's own per-corner radii `[tl, tr, br, bl]`.
    pub radii: [f32; 4],
    /// Where the focus ring and hover tint paint instead of `shape`, as a pill (see
    /// [`crate::El::outline_inset`]).
    pub outline: Option<Rect>,
    pub press: bool,
    pub focusable: bool,
    pub role: Option<Arc<str>>,
    pub label: Option<Arc<str>>,
    pub checked: Option<bool>,
    pub layer: u8,
    pub clip: Option<Rect>,
    pub clip_round: Option<RoundedClip>,
    /// Index in [`Scene::hits`] of the nearest ancestor element with a hit
    /// target (always smaller than this target's own index).
    pub parent: Option<u32>,
    /// Accessibility value, selection, range and live-region facts.
    pub access: Option<Arc<AccessInfo>>,
    /// Wrapper created by `El::accessible_tree`: exposed as a group even
    /// though its children paint and hit-test normally.
    pub access_tree: bool,
    /// Inside a region that floats over the page without blocking it (a notification stack).
    /// See [`crate::El::modeless`].
    pub modeless: bool,
}

impl HitTarget {
    /// An inert, unkeyed target covering `rect` (its own shape is `rect` too).
    #[must_use]
    pub fn new(rect: Rect) -> Self {
        Self {
            rect,
            shape: rect,
            ..Self::default()
        }
    }

    /// The element key.
    #[must_use]
    pub fn with_key(mut self, key: impl Into<Arc<str>>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// Whether the keyboard and assistive technology reach this target while `input_layer`
    /// (see [`Scene::input_layer`]) holds input: its own layer, or a modeless region while no
    /// overlay is open.
    #[must_use]
    pub const fn takes_input(&self, input_layer: u8) -> bool {
        self.layer == input_layer || (self.modeless && input_layer == 0)
    }

    /// The element's own per-corner radii `[tl, tr, br, bl]`.
    #[must_use]
    pub const fn with_radii(mut self, radii: [f32; 4]) -> Self {
        self.radii = radii;
        self
    }

    /// The accessibility role.
    #[must_use]
    pub fn with_role(mut self, role: impl Into<Arc<str>>) -> Self {
        self.role = Some(role.into());
        self
    }

    /// Paint/input layer (higher is above).
    #[must_use]
    pub const fn with_layer(mut self, layer: u8) -> Self {
        self.layer = layer;
        self
    }

    /// Scissor rectangle the target is clipped to.
    #[must_use]
    pub const fn with_clip(mut self, clip: Rect) -> Self {
        self.clip = Some(clip);
        self
    }

    /// Rounded clip outline.
    #[must_use]
    pub const fn with_clip_round(mut self, clip_round: RoundedClip) -> Self {
        self.clip_round = Some(clip_round);
        self
    }
}

/// Geometry of one laid-out [`crate::El::text_input`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct InputRegion {
    pub key: Option<Arc<str>>,
    /// Visible text area (the input's box minus padding).
    pub rect: Rect,
    /// Horizontal scroll applied this frame.
    pub scroll_x: f32,
    /// The caret as drawn (also while it is blinked off): the IME candidate
    /// window anchors to it.
    pub caret: Rect,
    /// The IME composition, when one is shown.
    pub preedit: Option<Rect>,
    /// Font of the text, for mapping a pointer x back to a character.
    pub size: f32,
    pub mono: bool,
    pub bold: bool,
    pub layer: u8,
}
