use crate::access::AccessInfo;
use crate::el::El;
use crate::geometry::{Color, Rect};
use crate::image::Image;
use crate::layout::{Inherit, LayoutCx, layout_node};
use crate::scroll::{RoundedClip, ScrollRegion};
use crate::style::FontWeight;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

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

    /// Paint into the backdrop layer that is blurred for glass panels.
    #[must_use]
    pub const fn with_backdrop(mut self, backdrop: bool) -> Self {
        self.backdrop = backdrop;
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

    /// Wrap inside the rect width, at most `max_lines` lines (0 = all).
    #[must_use]
    pub const fn with_wrap(mut self, max_lines: u16) -> Self {
        self.wrap = true;
        self.max_lines = max_lines;
        self
    }

    /// End cut-off text with `…`.
    #[must_use]
    pub const fn with_ellipsis(mut self, ellipsis: bool) -> Self {
        self.ellipsis = ellipsis;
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
}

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

    /// Whether the target reacts to presses.
    #[must_use]
    pub const fn with_press(mut self, press: bool) -> Self {
        self.press = press;
        self
    }

    /// Whether the target can take keyboard focus.
    #[must_use]
    pub const fn with_focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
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

    /// The element's own unclipped rect.
    #[must_use]
    pub const fn with_shape(mut self, shape: Rect) -> Self {
        self.shape = shape;
        self
    }

    /// The element's own per-corner radii `[tl, tr, br, bl]`.
    #[must_use]
    pub const fn with_radii(mut self, radii: [f32; 4]) -> Self {
        self.radii = radii;
        self
    }

    /// Whether the target reacts to presses.
    #[must_use]
    pub const fn with_press(mut self, press: bool) -> Self {
        self.press = press;
        self
    }

    /// Whether the target can take keyboard focus.
    #[must_use]
    pub const fn with_focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
        self
    }

    /// The accessibility role.
    #[must_use]
    pub fn with_role(mut self, role: impl Into<Arc<str>>) -> Self {
        self.role = Some(role.into());
        self
    }

    /// The accessible label.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<Arc<str>>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Checked state of a checkbox, switch or radio.
    #[must_use]
    pub const fn with_checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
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

    /// Index of the enclosing hit target in the scene.
    #[must_use]
    pub const fn with_parent(mut self, parent: u32) -> Self {
        self.parent = Some(parent);
        self
    }

    /// Accessibility value, selection, range and live-region facts.
    #[must_use]
    pub fn with_access(mut self, access: AccessInfo) -> Self {
        self.access = Some(Arc::new(access));
        self
    }

    /// Mark this hit as an accessibility group wrapper.
    #[must_use]
    pub const fn with_access_tree(mut self, access_tree: bool) -> Self {
        self.access_tree = access_tree;
        self
    }
}

/// What one [`LayoutNode`] draws.
#[derive(Clone, Debug, PartialEq)]
pub enum LayoutKind {
    Container,
    /// A text run and the face it is shaped in.
    Text {
        content: String,
        size: f32,
        mono: bool,
        weight: FontWeight,
        wrap: bool,
        ink_slack: f32,
    },
    Icon,
    Image,
    Divider,
    Input,
}

/// One laid-out element: its place in the tree, style and unrounded rect.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct LayoutNode {
    pub depth: usize,
    pub rect: Rect,
    pub style: crate::style::Style,
    pub kind: LayoutKind,
    pub key: Option<Arc<str>>,
    pub role: Option<Arc<str>>,
    pub press: bool,
}

/// Everything one frame needs: primitives to paint and targets to hit. Build
/// one with [`Scene::default`] and the `with_*` methods, or with [`build_scene`].
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct Scene {
    pub rects: Vec<RectPrimitive>,
    pub texts: Vec<TextPrimitive>,
    pub icons: Vec<IconPrimitive>,
    pub images: Vec<ImagePrimitive>,
    pub hits: Vec<HitTarget>,
    /// Horizontal scroll containers, outer before inner.
    pub scrolls: Vec<ScrollRegion>,
    /// Laid-out text inputs (caret position for the IME, hit testing of text).
    pub inputs: Vec<InputRegion>,
    /// Indices into `rects` of the blinking carets ([`crate::El::blink`]).
    pub blinkers: Vec<u32>,
    /// Indices into `rects` of pulsing loading fills with their phase ([`crate::El::pulse`]).
    pub pulsers: Vec<(u32, u8)>,
    /// Like `pulsers`, but stepped ([`crate::El::pulse_stepped`]).
    pub step_pulsers: Vec<(u32, u8)>,
    /// Like `pulsers`, but the worker dock dot wave ([`crate::El::pulse_wave`]).
    pub wave_pulsers: Vec<(u32, u8)>,
    /// Shimmering texts ([`crate::El::shimmer`]).
    pub shimmers: Vec<Shimmer>,
    /// Indices into `icons` of the spinning icons with their steps per turn ([`crate::El::spin`]).
    pub spinners: Vec<(u32, u8)>,
    /// Indices into `icons` of the icons whose rotation eases, with their keys
    /// ([`crate::El::rotate_eased`]).
    pub turners: Vec<(u32, Arc<str>)>,
    /// Elements with enter and exit motion and the primitives they painted ([`crate::El::enter`]).
    pub enters: Vec<EnterRange>,
    /// Skeleton placeholder bars swept by the runtime ([`crate::El::sweep`]).
    pub sweeps: Vec<Sweep>,
    /// Elements with a keyframed flash ([`crate::El::flash`]).
    pub flashes: Vec<FlashRange>,
    /// Collapsible elements whose reveal is mid-flight ([`crate::El::collapse`]).
    pub collapses: Vec<CollapseRange>,
    /// Indices into `rects` of fills that ease between view states, with their element key.
    pub fadables: Vec<(u32, Arc<str>)>,
    pub tree: String,
    /// Laid-out elements in pre-order with unrounded rects, filled together with
    /// [`Scene::tree`] for geometry checks.
    pub nodes: Vec<LayoutNode>,
    /// True when the frame contains an [`crate::El::accessible_tree`] wrapper. Accessibility
    /// uses this O(1) hint to skip the ordinary flat path only when grouping is present.
    pub has_access_tree: bool,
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

impl Scene {
    /// Replace the rectangles.
    #[must_use]
    pub fn with_rects(mut self, rects: Vec<RectPrimitive>) -> Self {
        self.rects = rects;
        self
    }

    /// Replace the text runs.
    #[must_use]
    pub fn with_texts(mut self, texts: Vec<TextPrimitive>) -> Self {
        self.texts = texts;
        self
    }

    /// Replace the icons.
    #[must_use]
    pub fn with_icons(mut self, icons: Vec<IconPrimitive>) -> Self {
        self.icons = icons;
        self
    }

    /// Replace the images.
    #[must_use]
    pub fn with_images(mut self, images: Vec<ImagePrimitive>) -> Self {
        self.images = images;
        self
    }

    /// Replace the hit targets.
    #[must_use]
    pub fn with_hits(mut self, hits: Vec<HitTarget>) -> Self {
        self.hits = hits;
        self
    }

    /// Replace the horizontal scroll regions.
    #[must_use]
    pub fn with_scrolls(mut self, scrolls: Vec<ScrollRegion>) -> Self {
        self.scrolls = scrolls;
        self
    }

    /// Whether the scene has no primitives (hit targets are not counted).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.rects.is_empty()
            && self.texts.is_empty()
            && self.icons.is_empty()
            && self.images.is_empty()
    }

    /// Fingerprint of everything that is painted (rects, text, icons), not of
    /// hit targets or the debug tree. Equal hashes mean equal pixels, so a host
    /// can skip a frame whose scene was rebuilt but did not change.
    #[must_use]
    pub fn render_hash(&self) -> u64 {
        let mut h = Fnv::new();
        h.word(self.rects.len() as u64);
        for r in &self.rects {
            h.rect(r.rect);
            h.floats([r.radius, r.border_width]);
            h.floats(r.radii.unwrap_or([f32::NAN; 4]));
            h.color(r.fill);
            h.color(r.border_color);
            h.word(u64::from(r.backdrop) | u64::from(r.glass) << 1 | u64::from(r.layer) << 8);
            h.clip(r.clip, r.clip_round);
        }
        h.word(self.texts.len() as u64);
        for t in &self.texts {
            h.rect(t.rect);
            h.bytes(t.content.as_bytes());
            h.floats([t.size]);
            h.color(t.color);
            h.word(
                u64::from(t.mono)
                    | u64::from(t.italic) << 1
                    | u64::from(t.wrap) << 2
                    | u64::from(t.ellipsis) << 3
                    | u64::from(t.layer) << 8
                    | u64::from(t.weight.value()) << 16
                    | u64::from(t.max_lines) << 32,
            );
            h.clip(t.clip, t.clip_round);
        }
        h.word(self.images.len() as u64);
        for i in &self.images {
            h.rect(i.rect);
            h.word(i.image.id());
            h.word(u64::from(i.layer));
            h.clip(i.clip, i.clip_round);
        }
        h.word(self.icons.len() as u64);
        for i in &self.icons {
            h.rect(i.rect);
            h.bytes(i.source.as_bytes());
            h.color(i.color);
            h.word(u64::from(i.layer));
            h.floats([i.rotation]);
            h.clip(i.clip, i.clip_round);
        }
        h.0
    }

    /// The whole scene (hits and tree text included) projected by `factor`.
    #[must_use]
    pub fn scaled(&self, factor: f32) -> Self {
        let mut out = Self::default();
        self.scaled_into(factor, &mut out);
        out
    }

    /// Project only render primitives into `out` for a given scale factor.
    ///
    /// Reuses `out`'s allocations (including text strings) so a live window
    /// can rescale on hover/animation without reallocating the whole scene.
    /// Hit targets and the debug tree are omitted; use [`Scene::scaled_into`]
    /// when they are needed.
    pub fn scaled_for_render_into(&self, factor: f32, out: &mut Self) {
        self.scaled_into_inner(factor, out, false);
    }

    /// Project render primitives for `factor` into a fresh scene.
    #[must_use]
    pub fn scaled_for_render(&self, factor: f32) -> Self {
        let mut out = Self::default();
        self.scaled_for_render_into(factor, &mut out);
        out
    }

    /// Project the full scene (including hits and tree text) into `out`,
    /// reusing existing allocations where possible.
    pub fn scaled_into(&self, factor: f32, out: &mut Self) {
        self.scaled_into_inner(factor, out, true);
    }

    fn scaled_into_inner(&self, factor: f32, out: &mut Self, include_hits: bool) {
        let factor = if factor.is_finite() && factor > 0.0 {
            factor
        } else {
            1.0
        };
        self.scale_rects(factor, out);
        self.scale_texts(factor, out);
        self.scale_icons(factor, out);
        self.scale_images(factor, out);
        if include_hits {
            self.scale_targets(factor, out);
            out.tree.clear();
            out.tree.push_str(&self.tree);
        } else {
            out.hits.clear();
            out.scrolls.clear();
            out.inputs.clear();
            out.tree.clear();
        }
        out.has_access_tree = self.has_access_tree;
    }

    fn scale_rects(&self, factor: f32, out: &mut Self) {
        out.rects.clear();
        out.rects.reserve(self.rects.len());
        let snap = !is_whole(factor);
        for item in &self.rects {
            out.rects.push(RectPrimitive {
                rect: if snap {
                    snap_rect(item.rect, factor)
                } else {
                    scale_rect(item.rect, factor)
                },
                radius: item.radius * factor,
                radii: item.radii.map(|r| r.map(|v| v * factor)),
                fill: item.fill,
                border_width: if snap {
                    snap_border(item.border_width, factor)
                } else {
                    item.border_width * factor
                },
                border_color: item.border_color,
                backdrop: item.backdrop,
                glass: item.glass,
                clip: item.clip.map(|c| scale_rect(c, factor)),
                clip_round: item.clip_round.map(|c| c.scaled(factor)),
                layer: item.layer,
            });
        }
    }

    fn scale_texts(&self, factor: f32, out: &mut Self) {
        let text_count = self.texts.len();
        if out.texts.len() > text_count {
            out.texts.truncate(text_count);
        }
        for (index, item) in self.texts.iter().enumerate() {
            let rect = scale_rect(item.rect, factor);
            let clip = item.clip.map(|c| scale_rect(c, factor));
            let clip_round = item.clip_round.map(|c| c.scaled(factor));
            let size = item.size * factor;
            if let Some(target) = out.texts.get_mut(index) {
                if target.content != item.content {
                    target.content.clear();
                    target.content.push_str(&item.content);
                }
                target.rect = rect;
                target.size = size;
                target.color = item.color;
                target.mono = item.mono;
                target.no_ligatures = item.no_ligatures;
                target.family = item.family.clone();
                target.weight = item.weight;
                target.italic = item.italic;
                target.wrap = item.wrap;
                target.max_lines = item.max_lines;
                target.ellipsis = item.ellipsis;
                target.ink_slack = item.ink_slack * factor;
                target.clip = clip;
                target.clip_round = clip_round;
                target.layer = item.layer;
            } else {
                out.texts.push(TextPrimitive {
                    rect,
                    content: item.content.clone(),
                    size,
                    color: item.color,
                    mono: item.mono,
                    no_ligatures: item.no_ligatures,
                    family: item.family.clone(),
                    weight: item.weight,
                    italic: item.italic,
                    wrap: item.wrap,
                    max_lines: item.max_lines,
                    ellipsis: item.ellipsis,
                    ink_slack: item.ink_slack * factor,
                    clip,
                    clip_round,
                    layer: item.layer,
                });
            }
        }
    }

    fn scale_icons(&self, factor: f32, out: &mut Self) {
        out.icons.clear();
        out.icons.reserve(self.icons.len());
        for item in &self.icons {
            out.icons.push(IconPrimitive {
                rect: scale_rect(item.rect, factor),
                source: item.source,
                color: item.color,
                clip: item.clip.map(|c| scale_rect(c, factor)),
                clip_round: item.clip_round.map(|c| c.scaled(factor)),
                layer: item.layer,
                rotation: item.rotation,
            });
        }
    }

    fn scale_images(&self, factor: f32, out: &mut Self) {
        out.images.clear();
        for item in &self.images {
            out.images.push(ImagePrimitive {
                rect: scale_rect(item.rect, factor),
                image: Arc::clone(&item.image),
                clip: item.clip.map(|c| scale_rect(c, factor)),
                clip_round: item.clip_round.map(|c| c.scaled(factor)),
                layer: item.layer,
            });
        }
    }

    fn scale_targets(&self, factor: f32, out: &mut Self) {
        out.hits.clear();
        out.hits.reserve(self.hits.len());
        for item in &self.hits {
            out.hits.push(HitTarget {
                key: item.key.clone(),
                rect: scale_rect(item.rect, factor),
                shape: scale_rect(item.shape, factor),
                radii: item.radii.map(|v| v * factor),
                outline: item.outline.map(|r| scale_rect(r, factor)),
                press: item.press,
                focusable: item.focusable,
                role: item.role.clone(),
                label: item.label.clone(),
                checked: item.checked,
                layer: item.layer,
                clip: item.clip.map(|c| scale_rect(c, factor)),
                clip_round: item.clip_round.map(|c| c.scaled(factor)),
                parent: item.parent,
                access: item.access.clone(),
                access_tree: item.access_tree,
            });
        }
        out.inputs.clear();
        for item in &self.inputs {
            let mut region = item.clone();
            region.rect = scale_rect(item.rect, factor);
            region.scroll_x *= factor;
            region.caret = scale_rect(item.caret, factor);
            region.preedit = item.preedit.map(|r| scale_rect(r, factor));
            region.size *= factor;
            out.inputs.push(region);
        }
        out.scrolls.clear();
        for item in &self.scrolls {
            let mut region = item.clone();
            region.rect = scale_rect(item.rect, factor);
            region.port = scale_rect(item.port, factor);
            region.content_width *= factor;
            region.offset_x *= factor;
            region.max_offset_x *= factor;
            region.track = item.track.map(|t| scale_rect(t, factor));
            region.thumb = item.thumb.map(|t| scale_rect(t, factor));
            region.clip = item.clip.map(|c| scale_rect(c, factor));
            region.clip_round = item.clip_round.map(|c| c.scaled(factor));
            out.scrolls.push(region);
        }
    }
}

/// A whole-number scale keeps logical px edges on device px (1x, 2x, 3x).
fn is_whole(factor: f32) -> bool {
    (factor - factor.round()).abs() < 1e-3
}

/// Scale a rect and put its four edges on device pixels, so a fill ends and a
/// border starts on a pixel boundary (1.25x / 1.5x would blur both). A
/// non-empty rect stays at least one device pixel wide and high.
fn snap_rect(rect: Rect, factor: f32) -> Rect {
    let edge = |logical: f32| (logical * factor).round();
    let (x0, y0) = (edge(rect.x), edge(rect.y));
    let (x1, y1) = (edge(rect.x + rect.w), edge(rect.y + rect.h));
    let span = |from: f32, to: f32, logical: f32| {
        if logical > 0.0 {
            (to - from).max(1.0)
        } else {
            0.0
        }
    };
    Rect::new(x0, y0, span(x0, x1, rect.w), span(y0, y1, rect.h))
}

/// A border is a whole number of device pixels, never thinner than one.
fn snap_border(width: f32, factor: f32) -> f32 {
    if width > 0.0 {
        (width * factor).round().max(1.0)
    } else {
        0.0
    }
}

fn scale_rect(rect: Rect, factor: f32) -> Rect {
    Rect::new(
        rect.x * factor,
        rect.y * factor,
        rect.w * factor,
        rect.h * factor,
    )
}

/// Lay out `root` in a `width` x `height` box and return its scene.
#[must_use]
pub fn build_scene(root: &El, width: f32, height: f32) -> Scene {
    build_scene_with_motion(root, width, height, &HashMap::new())
}

pub(crate) fn build_scene_with_motion(
    root: &El,
    width: f32,
    height: f32,
    motion_overrides: &HashMap<String, [f32; 2]>,
) -> Scene {
    build_scene_with_scroll(root, width, height, motion_overrides, &HashMap::new())
}

/// Like [`build_scene_with_motion`] with horizontal scroll offsets by element key.
pub(crate) fn build_scene_with_scroll(
    root: &El,
    width: f32,
    height: f32,
    motion_overrides: &HashMap<String, [f32; 2]>,
    scroll_x: &HashMap<String, f32>,
) -> Scene {
    let mut scene = Scene::default();
    let cx = LayoutCx {
        lookup_motion: &|key| motion_overrides.get(key).copied(),
        lookup_scroll: &|key| scroll_x.get(key).copied().unwrap_or(0.0),
        lookup_collapse: &|_| None,
        trace: true,
        text_pool: &RefCell::default(),
        lookup_field: &|_| None,
        viewport: Rect::new(0.0, 0.0, width.max(1.0), height.max(1.0)),
    };
    build_scene_into(root, width, height, &cx, &mut scene);
    scene
}

pub(crate) fn build_scene_into(
    root: &El,
    width: f32,
    height: f32,
    cx: &LayoutCx<'_>,
    scene: &mut Scene,
) {
    scene.nodes.clear();
    scene.rects.clear();
    scene.icons.clear();
    scene.images.clear();
    scene.hits.clear();
    scene.scrolls.clear();
    scene.inputs.clear();
    scene.blinkers.clear();
    scene.pulsers.clear();
    scene.step_pulsers.clear();
    scene.wave_pulsers.clear();
    scene.shimmers.clear();
    scene.spinners.clear();
    scene.turners.clear();
    scene.enters.clear();
    scene.sweeps.clear();
    scene.flashes.clear();
    scene.collapses.clear();
    scene.fadables.clear();
    scene.tree.clear();
    scene.has_access_tree = false;
    // The previous build's text buffers are refilled instead of reallocated.
    cx.text_pool
        .borrow_mut()
        .extend(scene.texts.drain(..).map(|text| text.content));
    let root_rect = Rect::new(0.0, 0.0, width.max(1.0), height.max(1.0));
    layout_node(root, root_rect, Inherit::ROOT, cx, scene);
    // Keep spare buffers only for about as many texts as this build used.
    cx.text_pool
        .borrow_mut()
        .truncate(scene.texts.len().max(64));
}

/// FNV-1a over the bit patterns of the painted fields.
struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn word(&mut self, value: u64) {
        for byte in value.to_le_bytes() {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }

    fn bytes(&mut self, bytes: &[u8]) {
        self.word(bytes.len() as u64);
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }

    fn floats<const N: usize>(&mut self, values: [f32; N]) {
        for value in values {
            self.word(u64::from(value.to_bits()));
        }
    }

    fn rect(&mut self, rect: Rect) {
        self.floats([rect.x, rect.y, rect.w, rect.h]);
    }

    fn color(&mut self, color: Color) {
        self.word(u64::from(u32::from_le_bytes([
            color.r, color.g, color.b, color.a,
        ])));
    }

    fn clip(&mut self, clip: Option<Rect>, round: Option<RoundedClip>) {
        match clip {
            Some(rect) => {
                self.word(1);
                self.rect(rect);
            }
            None => self.word(0),
        }
        match round {
            Some(round) => {
                self.word(1);
                self.rect(round.rect);
                self.floats(round.radii);
            }
            None => self.word(0),
        }
    }
}
