mod hash;
mod hit;
mod primitives;
mod scale;
pub use self::hit::{HitInfo, HitTarget, InputRegion};
pub use self::primitives::{
    CollapseRange, EnterRange, FlashRange, IconPrimitive, ImagePrimitive, RectPrimitive,
    SHIMMER_LAYERS, Shimmer, Sweep, TextPrimitive,
};

use crate::access::AccessInfo;
use crate::el::El;
use crate::geometry::{Color, Rect};
use crate::image::Image;
use crate::layout::{Inherit, LayoutCx, layout_node};
use crate::scroll::{RoundedClip, ScrollRegion};
use crate::style::FontWeight;
use lumen_input::spans::{self, Span};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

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

impl Scene {
    /// Replace the icons.
    #[must_use]
    pub fn with_icons(mut self, icons: Vec<IconPrimitive>) -> Self {
        self.icons = icons;
        self
    }

    /// Replace the hit targets.
    #[must_use]
    pub fn with_hits(mut self, hits: Vec<HitTarget>) -> Self {
        self.hits = hits;
        self
    }

    /// The layer that takes input: the topmost one holding an interactive target outside a
    /// modeless region. An overlay (menu, dialog) raises it and so blocks what lies below; a
    /// modeless region does not.
    #[must_use]
    pub fn input_layer(&self) -> u8 {
        self.hits
            .iter()
            .filter(|hit| (hit.press || hit.focusable) && !hit.modeless)
            .map(|hit| hit.layer)
            .max()
            .unwrap_or(0)
    }

    /// Whether the scene has no primitives (hit targets are not counted).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.rects.is_empty()
            && self.texts.is_empty()
            && self.icons.is_empty()
            && self.images.is_empty()
    }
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
    let _span = spans::span(Span::Layout);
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
