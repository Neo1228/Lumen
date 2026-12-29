//! Draw primitives.

use super::*;

/// A filled, bordered rounded rectangle. Build one with [`RectPrimitive::new`]
/// and the `with_*` methods; new fields can be added without breaking callers.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct RectPrimitive {
    pub rect: Rect,
    pub radius: f32,
    /// Per-corner radii `[tl, tr, br, bl]`; `Some` overrides `radius`.
    pub radii: Option<[f32; 4]>,
    pub fill: Color,
    pub border_width: f32,
    pub border_color: Color,
    pub backdrop: bool,
    pub glass: bool,
    pub clip: Option<Rect>,
    /// Rounded outline the primitive is additionally clipped to (inside
    /// `clip`); `None` keeps the axis-aligned fast path.
    pub clip_round: Option<RoundedClip>,
    pub layer: u8,
}

impl RectPrimitive {
    /// A square-cornered fill of `rect`.
    #[must_use]
    pub fn new(rect: Rect, fill: Color) -> Self {
        Self {
            rect,
            fill,
            ..Self::default()
        }
    }

    /// Uniform corner radius.
    #[must_use]
    pub const fn with_radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    /// Per-corner radii `[tl, tr, br, bl]`; override the uniform radius.
    #[must_use]
    pub const fn with_radii(mut self, radii: [f32; 4]) -> Self {
        self.radii = Some(radii);
        self
    }

    /// Border of `width` px in `color`.
    #[must_use]
    pub const fn with_border(mut self, width: f32, color: Color) -> Self {
        self.border_width = width;
        self.border_color = color;
        self
    }

    /// Glass material (reads the blurred backdrop).
    #[must_use]
    pub const fn with_glass(mut self, glass: bool) -> Self {
        self.glass = glass;
        self
    }

    /// Scissor rectangle.
    #[must_use]
    pub const fn with_clip(mut self, clip: Rect) -> Self {
        self.clip = Some(clip);
        self
    }

    /// Rounded clip outline (inside the scissor).
    #[must_use]
    pub const fn with_clip_round(mut self, clip_round: RoundedClip) -> Self {
        self.clip_round = Some(clip_round);
        self
    }

    /// Paint layer (higher is above).
    #[must_use]
    pub const fn with_layer(mut self, layer: u8) -> Self {
        self.layer = layer;
        self
    }

    /// Effective per-corner radii `[tl, tr, br, bl]`.
    #[must_use]
    pub fn corner_radii(&self) -> [f32; 4] {
        self.radii.unwrap_or([self.radius; 4])
    }
}

/// The primitives painted by one element with enter motion ([`crate::El::enter`]): index ranges
/// into the scene's arrays, in paint order.
#[derive(Clone, Debug, PartialEq)]
pub struct EnterRange {
    pub enter: crate::runtime::Enter,
    /// The element's box, the frame of reference of the scale and the slide.
    pub rect: Rect,
    pub rects: std::ops::Range<u32>,
    pub texts: std::ops::Range<u32>,
    pub icons: std::ops::Range<u32>,
    pub images: std::ops::Range<u32>,
}

/// A rounded placeholder bar whose highlight band the runtime sweeps ([`crate::El::sweep`]):
/// the strips that paint the band follow the bar's own primitive in `Scene::rects`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sweep {
    /// Index of the first overlay strip; the others follow.
    pub first: u32,
    /// The bar's box.
    pub rect: Rect,
    pub radius: f32,
    pub radii: Option<[f32; 4]>,
    /// Inherited scissor of the bar.
    pub clip: Option<Rect>,
    pub layer: u8,
    /// Band colour mixed over the bar fill.
    pub highlight: Color,
}

/// Primitives painted by one element with a keyframed flash ([`crate::El::flash`]): index
/// ranges into the scene's arrays, in paint order.
#[derive(Clone, Debug, PartialEq)]
pub struct FlashRange {
    pub key: Arc<str>,
    pub flash: crate::runtime::Flash,
    pub rect: Rect,
    pub rects: std::ops::Range<u32>,
    pub texts: std::ops::Range<u32>,
    pub icons: std::ops::Range<u32>,
    pub images: std::ops::Range<u32>,
}

/// Primitives painted inside a collapsible whose shown fraction is `progress` ([`crate::El::collapse`]):
/// the runtime multiplies their opacity by it while the height reveal runs.
#[derive(Clone, Debug, PartialEq)]
pub struct CollapseRange {
    pub progress: f32,
    pub rects: std::ops::Range<u32>,
    pub texts: std::ops::Range<u32>,
    pub icons: std::ops::Range<u32>,
    pub images: std::ops::Range<u32>,
}

/// Overlay layers of a shimmering text ([`crate::El::shimmer`]).
pub const SHIMMER_LAYERS: usize = 3;

/// A shimmering text: the three overlay texts that follow the base text in `Scene::texts`, whose
/// clip the runtime moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shimmer {
    /// Index of the first overlay (the widest band); the others follow.
    pub first: u32,
    /// The text's box, which the band crosses.
    pub area: Rect,
    /// Clip the text already had; the band stays inside it.
    pub clip: Option<Rect>,
    /// Font size, for the width of the band.
    pub size: f32,
}

/// An SVG icon tinted with one colour. Build one with [`IconPrimitive::new`].
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct IconPrimitive {
    pub rect: Rect,
    pub source: &'static str,
    pub color: Color,
    pub clip: Option<Rect>,
    pub clip_round: Option<RoundedClip>,
    pub layer: u8,
    /// Clockwise rotation about the rect's centre, in radians.
    pub rotation: f32,
}

impl IconPrimitive {
    /// An unclipped icon of `source` SVG markup in `rect`.
    #[must_use]
    pub fn new(rect: Rect, source: &'static str, color: Color) -> Self {
        Self {
            rect,
            source,
            color,
            ..Self::default()
        }
    }

    /// Scissor rectangle.
    #[must_use]
    pub const fn with_clip(mut self, clip: Rect) -> Self {
        self.clip = Some(clip);
        self
    }

    /// Rounded clip outline (inside the scissor).
    #[must_use]
    pub const fn with_clip_round(mut self, clip_round: RoundedClip) -> Self {
        self.clip_round = Some(clip_round);
        self
    }

    /// Paint layer (higher is above).
    #[must_use]
    pub const fn with_layer(mut self, layer: u8) -> Self {
        self.layer = layer;
        self
    }

    /// Clockwise rotation about the rect's centre, in radians.
    #[must_use]
    pub const fn with_rotation(mut self, rotation: f32) -> Self {
        self.rotation = rotation;
        self
    }
}

/// A raster image painted into `rect` (scaled to fit).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ImagePrimitive {
    pub rect: Rect,
    pub image: Arc<Image>,
    pub clip: Option<Rect>,
    pub clip_round: Option<RoundedClip>,
    pub layer: u8,
}

impl ImagePrimitive {
    /// An unclipped image in `rect`.
    #[must_use]
    pub const fn new(rect: Rect, image: Arc<Image>) -> Self {
        Self {
            rect,
            image,
            clip: None,
            clip_round: None,
            layer: 0,
        }
    }

    /// Scissor rectangle.
    #[must_use]
    pub const fn with_clip(mut self, clip: Rect) -> Self {
        self.clip = Some(clip);
        self
    }

    /// Paint layer (higher is above).
    #[must_use]
    pub const fn with_layer(mut self, layer: u8) -> Self {
        self.layer = layer;
        self
    }
}

/// A run of text in one style. Build one with [`TextPrimitive::new`].
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct TextPrimitive {
    pub rect: Rect,
    pub content: String,
    pub size: f32,
    pub color: Color,
    pub mono: bool,
    /// Shape with `liga`/`clig`/`calt`/`dlig` off (see [`crate::TextSpec::no_ligatures`]).
    pub no_ligatures: bool,
    /// Named font family; `None` uses the default mono or proportional face.
    pub family: Option<Arc<str>>,
    pub weight: FontWeight,
    pub italic: bool,
    /// Wrap inside `rect.w` (see [`crate::TextSpec::wrap`]).
    pub wrap: bool,
    /// Line limit of a wrapping text (0 = none).
    pub max_lines: u16,
    /// Cut-off text ends with `…`.
    pub ellipsis: bool,
    /// When positive, a run whose glyphs are narrower than the box by at most
    /// this much is painted centred in it.
    pub ink_slack: f32,
    pub clip: Option<Rect>,
    pub clip_round: Option<RoundedClip>,
    pub layer: u8,
}

impl TextPrimitive {
    /// Regular proportional text of `size` px in `color`.
    #[must_use]
    pub fn new(rect: Rect, content: impl Into<String>, size: f32, color: Color) -> Self {
        Self {
            rect,
            content: content.into(),
            size,
            color,
            ..Self::default()
        }
    }

    /// Scissor rectangle.
    #[must_use]
    pub const fn with_clip(mut self, clip: Rect) -> Self {
        self.clip = Some(clip);
        self
    }

    /// Rounded clip outline (inside the scissor).
    #[must_use]
    pub const fn with_clip_round(mut self, clip_round: RoundedClip) -> Self {
        self.clip_round = Some(clip_round);
        self
    }

    /// Paint layer (higher is above).
    #[must_use]
    pub const fn with_layer(mut self, layer: u8) -> Self {
        self.layer = layer;
        self
    }
}
