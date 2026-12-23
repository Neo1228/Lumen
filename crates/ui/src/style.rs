use std::sync::Arc;

use crate::geometry::{Align, Color, Direction, Edges, Justify, Motion, Position, Size};
use crate::scroll::{Overflow, ScrollbarStyle};

/// Line box height of a single-line text run as a multiple of its font size.
pub const TEXT_LINE_HEIGHT_RATIO: f32 = 1.35;
/// Horizontal padding inside a default text input (px).
pub const TEXT_INPUT_PAD_X_PX: f32 = 8.0;
/// Vertical padding inside a default text input, added above and below the text line (px).
pub const TEXT_INPUT_PAD_Y_PX: f32 = 6.0;
/// UI zoom clamp of the native window (1.0 = native).
pub const MIN_UI_ZOOM: f32 = 0.5;
pub const MAX_UI_ZOOM: f32 = 3.0;

/// Layout and paint properties of one element. [`Style::default`] is a plain
/// flow row; change fields directly or with the chained `with_*` methods. New
/// properties can be added without breaking callers (`#[non_exhaustive]`).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Style {
    pub direction: Direction,
    pub width: Size,
    pub height: Size,
    pub padding: Edges,
    pub gap: f32,
    pub align: Align,
    pub justify: Justify,
    pub position: Position,
    pub motion: Option<Motion>,
    pub fill: Option<Color>,
    /// Drop shadow layers painted under (or inside, for inset layers) the element.
    pub shadow: Option<crate::shadow::Shadow>,
    pub border: Option<Color>,
    pub border_width: f32,
    pub radius: f32,
    /// Optional per-corner radii `[top-left, top-right, bottom-right,
    /// bottom-left]`. When `Some`, overrides the uniform [`Style::radius`].
    pub radii: Option<[f32; 4]>,
    pub glass: bool,
    /// The element's own fill is a blinking caret: the runtime shows and hides
    /// it on the caret clock by patching the retained scene, without running
    /// the view or the layout again ([`crate::El::blink`]).
    pub blink: bool,
    /// Loading pulse: the fill's opacity breathes on [`crate::SHIMMER_PERIOD`]; 0 is off, else
    /// the phase offset in 1/255 of a period ([`crate::El::pulse`]).
    pub pulse: u8,
    /// The pulse steps instead of gliding ([`crate::El::pulse_stepped`]).
    pub pulse_stepped: bool,
    /// The pulse runs the worker dock dot wave (2 s, six steps a segment)
    /// ([`crate::El::pulse_wave`]).
    pub pulse_wave: bool,
    /// A highlight sweeps across the text over [`crate::SHIMMER_PERIOD`]
    /// ([`crate::El::shimmer`]).
    pub shimmer: Option<Color>,
    /// Icon rotation on the shared spinner clock: steps per turn (1..=254), [`crate::SPIN_SMOOTH`] for a
    /// continuous turn, 0 off ([`crate::El::spin`]).
    pub spin: u8,
    /// Static icon rotation in radians, clockwise ([`crate::El::rotate`]).
    pub rotation: f32,
    /// The rotation eases to a new angle when the view changes it ([`crate::El::rotate_eased`]).
    pub ease_rotation: bool,
    /// Enter and exit motion of the element and everything painted inside it
    /// ([`crate::El::enter`]).
    pub enter: Option<crate::runtime::Enter>,
    /// Highlight sweep across this element's paint (skeleton placeholder bars,
    /// [`crate::El::sweep`]).
    pub sweep: Option<Color>,
    /// Keyframed one-shot flash of the element and everything inside it
    /// ([`crate::El::flash`]).
    pub flash: Option<crate::runtime::Flash>,
    /// Collapsible height reveal: `Some(open)` expands or folds the element over
    /// [`crate::transitions::COLLAPSE_OPEN`] / [`crate::transitions::COLLAPSE_CLOSE`]
    /// ([`crate::El::collapse`]).
    pub collapse: Option<bool>,
    /// Optional curve for the collapse height reveal, instead of COLLAPSE_OPEN / COLLAPSE_CLOSE.
    pub collapse_curve: Option<crate::runtime::Transition>,
    /// The fill eases to a new colour when the view changes it ([`crate::El::fade_fill`]).
    pub fade_fill: bool,
    pub clip_children: bool,
    /// With `clip_children`: clip along this element's own (per-corner)
    /// radii instead of its plain rect. Off keeps the rect-only clip.
    pub clip_round: bool,
    /// `overflow-x`: [`Overflow::Scroll`] clips to the box and scrolls the
    /// content horizontally (needs a key for the offset to persist).
    pub overflow_x: Overflow,
    /// Explicit scrollable content width (excluding padding); estimated from
    /// the children when `None`.
    pub content_width: Option<f32>,
    pub scrollbar: Option<ScrollbarStyle>,
    pub layer: u8,
    /// `[x, y]` inset of the focus ring and hover tint from the element box, for a target
    /// larger than what it draws. The pointer target keeps the whole box.
    pub outline_inset: Option<[f32; 2]>,
    /// Lower/upper bounds of the laid-out width and height in px. A minimum
    /// wins over a maximum (CSS). Grow children are re-distributed around a
    /// clamped sibling like CSS flex "freeze" resolution.
    pub min_width: Option<f32>,
    pub max_width: Option<f32>,
    pub min_height: Option<f32>,
    pub max_height: Option<f32>,
    /// Width / height. Derives the one axis that is `Size::Auto` from the other.
    pub aspect_ratio: Option<f32>,
}

impl Style {
    /// Effective per-corner radii `[tl, tr, br, bl]` (uniform radius expanded
    /// when no per-corner radii were set). Values are not sanitized here.
    #[must_use]
    pub fn corner_radii(&self) -> [f32; 4] {
        self.radii.unwrap_or([self.radius; 4])
    }
}

/// `with_<field>` setters: one per public field, same name and type.
macro_rules! style_setters {
    ($($(#[$doc:meta])* $field:ident: $ty:ty => $name:ident),* $(,)?) => {
        impl Style {
            $(
                $(#[$doc])*
                #[must_use]
                pub const fn $name(mut self, $field: $ty) -> Self {
                    self.$field = $field;
                    self
                }
            )*
        }
    };
}

style_setters! {
    /// Focus ring and hover tint inset.
    outline_inset: Option<[f32; 2]> => with_outline_inset,
    /// Main axis of the children.
    direction: Direction => with_direction,
    /// Width rule.
    width: Size => with_width,
    /// Height rule.
    height: Size => with_height,
    /// Space between the border and the children.
    padding: Edges => with_padding,
    /// Space between children.
    gap: f32 => with_gap,
    /// Cross-axis alignment of the children.
    align: Align => with_align,
    /// Main-axis distribution of the children.
    justify: Justify => with_justify,
    /// Flow, absolute or backdrop placement.
    position: Position => with_position,
    /// Spring that animates the element toward its laid-out position.
    motion: Option<Motion> => with_motion,
    /// Background fill.
    fill: Option<Color> => with_fill,
    /// Drop shadow layers.
    shadow: Option<crate::shadow::Shadow> => with_shadow,
    /// Border colour.
    border: Option<Color> => with_border,
    /// Border width in logical px.
    border_width: f32 => with_border_width,
    /// Uniform corner radius.
    radius: f32 => with_radius,
    /// Per-corner radii `[tl, tr, br, bl]`.
    radii: Option<[f32; 4]> => with_radii,
    /// Glass material.
    glass: bool => with_glass,
    /// Blinking caret fill.
    blink: bool => with_blink,
    /// Loading pulse phase.
    pulse: u8 => with_pulse,
    /// Stepped pulse.
    pulse_stepped: bool => with_pulse_stepped,
    /// Worker dock dot wave.
    pulse_wave: bool => with_pulse_wave,
    /// Text shimmer highlight.
    shimmer: Option<Color> => with_shimmer,
    /// Spinner steps per turn.
    spin: u8 => with_spin,
    /// Static icon rotation.
    rotation: f32 => with_rotation,
    /// Ease rotation changes.
    ease_rotation: bool => with_ease_rotation,
    /// Enter and exit motion.
    enter: Option<crate::runtime::Enter> => with_enter,
    /// Highlight sweep over the element's paint.
    sweep: Option<Color> => with_sweep,
    /// Keyframed one-shot flash.
    flash: Option<crate::runtime::Flash> => with_flash,
    /// Collapsible height reveal state.
    collapse: Option<bool> => with_collapse,
    /// Ease fill changes.
    fade_fill: bool => with_fade_fill,
    /// Clip the children to this element.
    clip_children: bool => with_clip_children,
    /// Clip along the element's own radii.
    clip_round: bool => with_clip_round,
    /// Horizontal overflow behaviour.
    overflow_x: Overflow => with_overflow_x,
    /// Explicit scrollable content width.
    content_width: Option<f32> => with_content_width,
    /// Scrollbar appearance.
    scrollbar: Option<ScrollbarStyle> => with_scrollbar,
    /// Paint/input layer.
    layer: u8 => with_layer,
    /// Minimum width.
    min_width: Option<f32> => with_min_width,
    /// Maximum width.
    max_width: Option<f32> => with_max_width,
    /// Minimum height.
    min_height: Option<f32> => with_min_height,
    /// Maximum height.
    max_height: Option<f32> => with_max_height,
    /// Width / height ratio.
    aspect_ratio: Option<f32> => with_aspect_ratio,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            direction: Direction::Row,
            width: Size::Auto,
            height: Size::Auto,
            padding: Edges::default(),
            gap: 0.0,
            align: Align::Start,
            justify: Justify::Start,
            position: Position::Flow,
            motion: None,
            fill: None,
            shadow: None,
            border: None,
            border_width: 0.0,
            radius: 0.0,
            radii: None,
            glass: false,
            blink: false,
            pulse: 0,
            pulse_stepped: false,
            pulse_wave: false,
            shimmer: None,
            spin: 0,
            rotation: 0.0,
            ease_rotation: false,
            enter: None,
            sweep: None,
            flash: None,
            collapse: None,
            collapse_curve: None,
            fade_fill: false,
            clip_children: false,
            clip_round: false,
            overflow_x: Overflow::Visible,
            content_width: None,
            scrollbar: None,
            layer: 0,
            outline_inset: None,
            min_width: None,
            max_width: None,
            min_height: None,
            max_height: None,
            aspect_ratio: None,
        }
    }
}

/// Font weight steps the renderer maps to CSS-style numeric weights.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FontWeight {
    Thin,
    ExtraLight,
    Light,
    #[default]
    Regular,
    Medium,
    SemiBold,
    Bold,
    ExtraBold,
    Black,
}

impl FontWeight {
    /// The numeric weight (`100` thin ... `900` black).
    #[must_use]
    pub const fn value(self) -> u16 {
        match self {
            Self::Thin => 100,
            Self::ExtraLight => 200,
            Self::Light => 300,
            Self::Regular => 400,
            Self::Medium => 500,
            Self::SemiBold => 600,
            Self::Bold => 700,
            Self::ExtraBold => 800,
            Self::Black => 900,
        }
    }

    /// The weight step nearest to `value`, clamped to 100..=900.
    #[must_use]
    pub const fn from_value(value: u16) -> Self {
        match value {
            0..=149 => Self::Thin,
            150..=249 => Self::ExtraLight,
            250..=349 => Self::Light,
            350..=449 => Self::Regular,
            450..=549 => Self::Medium,
            550..=649 => Self::SemiBold,
            650..=749 => Self::Bold,
            750..=849 => Self::ExtraBold,
            _ => Self::Black,
        }
    }
}

/// A text element's content and face. Build one with [`TextSpec::new`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct TextSpec {
    pub content: String,
    pub size: f32,
    pub color: Color,
    pub mono: bool,
    /// Shape without ligatures and contextual alternates (`liga`, `clig`, `calt`,
    /// `dlig` off), so code keeps `=>` and `->` as plain glyph pairs. Set by
    /// [`TextSpec::with_mono`] and [`crate::El::mono`].
    pub no_ligatures: bool,
    /// Named font family; `None` uses the default mono or proportional face.
    pub family: Option<Arc<str>>,
    pub weight: FontWeight,
    /// Italic style. Geist has no italic face, so the renderer slants the
    /// upright glyphs by 14 degrees like Chromium's synthetic oblique; advance
    /// widths are unchanged.
    pub italic: bool,
    /// Break lines at word boundaries (and inside words that are wider than
    /// the box) instead of running past the right edge.
    pub wrap: bool,
    /// With `wrap`: show at most this many lines (0 = unlimited).
    pub max_lines: u16,
    /// Replace what does not fit (past the last line, or the right edge of a
    /// single non-wrapping line) with `…`.
    pub ellipsis: bool,
}

impl TextSpec {
    /// Regular proportional text of `size` px in `color`.
    #[must_use]
    pub fn new(content: impl Into<String>, size: f32, color: Color) -> Self {
        Self {
            content: content.into(),
            size,
            color,
            mono: false,
            no_ligatures: false,
            family: None,
            weight: FontWeight::Regular,
            italic: false,
            wrap: false,
            max_lines: 0,
            ellipsis: false,
        }
    }

    /// Wrap at word boundaries, showing at most `max_lines` (0 = all) lines.
    #[must_use]
    pub const fn with_wrap(mut self, max_lines: u16) -> Self {
        self.wrap = true;
        self.max_lines = max_lines;
        self
    }

    /// Mark cut-off text with `…`.
    #[must_use]
    pub const fn with_ellipsis(mut self, ellipsis: bool) -> Self {
        self.ellipsis = ellipsis;
        self
    }

    /// Monospace face.
    #[must_use]
    pub const fn with_mono(mut self, mono: bool) -> Self {
        self.mono = mono;
        self.no_ligatures = mono;
        self
    }

    /// Turn ligatures and contextual alternates off (or back on).
    #[must_use]
    pub const fn with_no_ligatures(mut self, off: bool) -> Self {
        self.no_ligatures = off;
        self
    }

    /// Named font family for this text run.
    #[must_use]
    pub fn with_family(mut self, family: impl Into<Arc<str>>) -> Self {
        self.family = Some(family.into());
        self
    }

    /// Font weight.
    #[must_use]
    pub const fn with_weight(mut self, weight: FontWeight) -> Self {
        self.weight = weight;
        self
    }

    /// Synthetic italic.
    #[must_use]
    pub const fn with_italic(mut self, italic: bool) -> Self {
        self.italic = italic;
        self
    }
}
