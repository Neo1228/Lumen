use crate::el::{El, HandlerKind, IconSpec, MAX_TREE_DEPTH, NodeKind};
use crate::geometry::{Color, Position, Rect};
use crate::runtime::SWEEP_LAYERS;
use crate::scene::{
    CollapseRange, EnterRange, FlashRange, HitTarget, IconPrimitive, ImagePrimitive, LayoutKind,
    LayoutNode, RectPrimitive, SHIMMER_LAYERS, Scene, Shimmer, Sweep, TextPrimitive,
};
use crate::scroll::{Overflow, RoundedClip, scroll_layout};
use crate::style::TextSpec;
use lumen_input::spans::{self, Count, Span};
use std::cell::RefCell;
use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

mod flow;
mod input;

#[cfg(test)]
pub(crate) use flow::intrinsic_size;
pub(crate) use flow::intrinsic_width;
pub(crate) use input::FieldRender;

static DEPTH_TRUNCATION_REPORTED: AtomicBool = AtomicBool::new(false);

/// A view deeper than [`MAX_TREE_DEPTH`] loses the nodes below the cap. That is
/// an authoring bug, so say so once per process (not per frame) on stderr.
/// Not a `debug_assert!`: the deep-chain tests (and any generated tree) must
/// keep laying out without aborting.
fn report_depth_truncation() {
    if !DEPTH_TRUNCATION_REPORTED.swap(true, Ordering::Relaxed) {
        eprintln!(
            "lumen-ui: view nested deeper than MAX_TREE_DEPTH ({MAX_TREE_DEPTH}); \
             nodes below the cap are not laid out"
        );
    }
}

/// Whether a depth truncation has been reported in this process.
#[cfg(test)]
pub(crate) fn depth_truncation_reported() -> bool {
    DEPTH_TRUNCATION_REPORTED.load(Ordering::Relaxed)
}

fn clip_intersection(a: Rect, b: Rect) -> Rect {
    let x1 = a.x.max(b.x);
    let y1 = a.y.max(b.y);
    let x2 = (a.x + a.w).min(b.x + b.w);
    let y2 = (a.y + a.h).min(b.y + b.h);
    Rect::new(x1, y1, (x2 - x1).max(0.0), (y2 - y1).max(0.0))
}

/// Clip inherited from ancestors: an axis-aligned scissor plus an optional
/// rounded outline (set by `clip_rounded` containers with a radius).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ClipState {
    pub(crate) rect: Option<Rect>,
    pub(crate) round: Option<RoundedClip>,
}

impl ClipState {
    pub(crate) const NONE: Self = Self {
        rect: None,
        round: None,
    };
}

/// Per-pass layout inputs: where animated children sit, and whether to write
/// the debug tree text (only `--tree` dumps and tests read it).
pub(crate) struct LayoutCx<'a> {
    pub(crate) lookup_motion: &'a dyn Fn(&str) -> Option<[f32; 2]>,
    pub(crate) lookup_scroll: &'a dyn Fn(&str) -> f32,
    /// Shown fraction (0..=1) of a collapsible element keyed by this key.
    pub(crate) lookup_collapse: &'a dyn Fn(&str) -> Option<f32>,
    pub(crate) trace: bool,
    /// Recycled `String`s for text primitives (see `build_scene_into`).
    pub(crate) text_pool: &'a RefCell<Vec<String>>,
    /// The window: anchored elements flip and shift to stay inside it.
    pub(crate) viewport: Rect,
    /// Editing state of the text input with this key.
    pub(crate) lookup_field: &'a dyn Fn(&str) -> Option<FieldRender<'a>>,
}

/// What a node inherits from its parent.
#[derive(Clone, Copy)]
pub(crate) struct Inherit {
    pub(crate) depth: usize,
    pub(crate) clip: ClipState,
    pub(crate) layer: u8,
    /// Index in `Scene::hits` of the nearest ancestor that has a hit target.
    pub(crate) parent: Option<u32>,
    /// Spare width a centred text child may have and still be centred on its glyphs.
    pub(crate) slack: f32,
}

impl Inherit {
    pub(crate) const ROOT: Self = Self {
        depth: 0,
        clip: ClipState::NONE,
        layer: 0,
        parent: None,
        slack: 0.0,
    };
}

/// Where one node sits while it is laid out.
#[derive(Clone, Copy)]
struct Frame {
    rect: Rect,
    depth: usize,
    clip: ClipState,
    layer: u8,
    parent: Option<u32>,
    slack: f32,
}

pub(crate) fn layout_node(
    el: &El,
    rect: Rect,
    inherit: Inherit,
    cx: &LayoutCx<'_>,
    scene: &mut Scene,
) {
    // Whole pixels: a fractional edge blurs hairlines. Rounding edges, not sizes, keeps
    // neighbours flush and whole-pixel sizes exact.
    let (left, top) = (rect.x.round(), rect.y.round());
    let rect = Rect::new(
        left,
        top,
        (rect.x + rect.w).round() - left,
        (rect.y + rect.h).round() - top,
    );
    let frame = Frame {
        rect,
        depth: inherit.depth,
        clip: inherit.clip,
        layer: el.style.layer.max(inherit.layer),
        parent: inherit.parent,
        slack: inherit.slack,
    };
    spans::count(Count::Nodes);
    let paint = spans::span(Span::Paint);
    let enter_start = el.style.enter.map(|_| EnterMark::of(scene));
    let flash_start = el
        .style
        .flash
        .filter(|_| el.key.is_some())
        .map(|_| EnterMark::of(scene));
    let collapse_start = el.style.collapse.map(|_| EnterMark::of(scene));
    if cx.trace {
        push_node(el, frame, scene);
    }
    push_paint(el, frame, scene);
    let hit = push_hit(el, frame, scene);
    let frame = Frame {
        parent: hit.or(frame.parent),
        ..frame
    };
    // A leaf only pushes its primitives (paint list); a container places its children.
    let container = matches!(el.kind, NodeKind::Container | NodeKind::AccessTree(_));
    let paint = if container {
        drop(paint);
        None
    } else {
        paint
    };
    lay_out_kind(el, frame, hit, cx, scene);
    drop(paint);
    let _paint = spans::span(Span::Paint);
    if let (Some(enter), Some(start)) = (el.style.enter, enter_start) {
        scene.enters.push(start.close(enter, frame.rect, scene));
    }
    if let (Some(flash), Some(key), Some(start)) = (el.style.flash, el.key.as_deref(), flash_start)
    {
        let [r, t, i, m] = start.0;
        let (rects, texts, icons, images) = if flash.own_paint {
            // Own paint is every rect pushed before the children (fill, shadow and ring).
            let own_end = if (r as usize) < scene.rects.len() {
                scene.rects.len() as u32
            } else {
                r
            };
            (r..own_end, t..t, i..i, m..m)
        } else {
            (
                r..scene.rects.len() as u32,
                t..scene.texts.len() as u32,
                i..scene.icons.len() as u32,
                m..scene.images.len() as u32,
            )
        };
        scene.flashes.push(FlashRange {
            key: Arc::from(key),
            flash,
            rect: frame.rect,
            rects,
            texts,
            icons,
            images,
        });
    }
    if let (Some(open), Some(start)) = (el.style.collapse, collapse_start) {
        let progress = el
            .key
            .as_deref()
            .and_then(|key| (cx.lookup_collapse)(key))
            .unwrap_or(if open { 1.0 } else { 0.0 });
        if progress > 0.0 && progress < 0.999 {
            let [r, t, i, m] = start.0;
            scene.collapses.push(CollapseRange {
                progress,
                rects: r..scene.rects.len() as u32,
                texts: t..scene.texts.len() as u32,
                icons: i..scene.icons.len() as u32,
                images: m..scene.images.len() as u32,
            });
        }
    }
}

fn push_node(el: &El, frame: Frame, scene: &mut Scene) {
    let kind = match &el.kind {
        NodeKind::Container | NodeKind::AccessTree(_) => LayoutKind::Container,
        NodeKind::Text(spec) => LayoutKind::Text {
            content: spec.content.clone(),
            size: spec.size,
            mono: spec.mono,
            weight: spec.weight,
            wrap: spec.wrap,
            ink_slack: frame.slack,
        },
        NodeKind::Icon(_) => LayoutKind::Icon,
        NodeKind::Image(_) => LayoutKind::Image,
        NodeKind::Divider => LayoutKind::Divider,
        NodeKind::Input(_) => LayoutKind::Input,
    };
    scene.nodes.push(LayoutNode {
        depth: frame.depth,
        rect: frame.rect,
        style: el.style,
        kind,
        key: el.key.clone(),
        role: el.role.clone(),
        press: el.handlers.iter().any(|h| h.kind == HandlerKind::Press),
    });
}

/// Where the primitive arrays stood when an element with enter motion began.
struct EnterMark([u32; 4]);

impl EnterMark {
    fn of(scene: &Scene) -> Self {
        Self([
            scene.rects.len() as u32,
            scene.texts.len() as u32,
            scene.icons.len() as u32,
            scene.images.len() as u32,
        ])
    }

    fn close(self, enter: crate::runtime::Enter, rect: Rect, scene: &Scene) -> EnterRange {
        let Self([r, t, i, m]) = self;
        EnterRange {
            enter,
            rect,
            rects: r..scene.rects.len() as u32,
            texts: t..scene.texts.len() as u32,
            icons: i..scene.icons.len() as u32,
            images: m..scene.images.len() as u32,
        }
    }
}

fn lay_out_kind(el: &El, frame: Frame, hit: Option<u32>, cx: &LayoutCx<'_>, scene: &mut Scene) {
    match &el.kind {
        NodeKind::Input(spec) => input::push_input(el, spec, frame, hit, cx, scene),
        NodeKind::Text(spec) => push_text(el, spec, frame, cx, scene),
        NodeKind::Icon(spec) => push_icon(el, spec, frame, cx, scene),
        NodeKind::Image(image) => push_image(el, image, frame, cx, scene),
        NodeKind::Divider => push_divider(el, frame, cx, scene),
        NodeKind::Container | NodeKind::AccessTree(_) => layout_container(el, frame, cx, scene),
    }
}

/// The element's own fill, shadow and border.
fn push_paint(el: &El, frame: Frame, scene: &mut Scene) {
    let has_shadow = el.style.shadow.is_some_and(|shadow| !shadow.is_empty());
    let has_paint = !matches!(el.kind, NodeKind::Divider)
        && (el.style.fill.is_some() || el.style.border_width > 0.0 || has_shadow);
    if !has_paint {
        return;
    }
    if let Some(shadow) = el.style.shadow.filter(|_| has_shadow) {
        push_shadow(el, frame, &shadow, scene);
    }
    if !matches!(el.kind, NodeKind::Divider)
        && (el.style.fill.is_some() || el.style.border_width > 0.0)
    {
        push_own_paint(el, frame, scene);
    }
}

/// The element's box-shadow layers: outer rings underneath the box, inset strips clipped to its
/// rounded outline.
fn push_shadow(el: &El, frame: Frame, shadow: &crate::shadow::Shadow, scene: &mut Scene) {
    let mut rects = Vec::new();
    crate::shadow::shadow_rects(frame.rect, el.style.corner_radii(), shadow, &mut rects);
    for rect in rects {
        let uniform = rect.radii;
        let same = uniform[1] == uniform[0] && uniform[2] == uniform[0] && uniform[3] == uniform[0];
        let (clip_round, radius, radii) = match rect.inset_clip {
            Some((radii, owner)) => (Some(RoundedClip { rect: owner, radii }), 0.0, None),
            None => (frame.clip.round, uniform[0], (!same).then_some(uniform)),
        };
        scene.rects.push(RectPrimitive {
            rect: rect.rect,
            // A hair of radius keeps the SDF rounded path on and tells audit/fit checks that
            // this is a shadow layer rather than a layout box.
            radius: radius.max(0.5),
            radii,
            fill: rect.color,
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
            backdrop: false,
            glass: false,
            clip: frame.clip.rect,
            clip_round,
            layer: frame.layer,
        });
    }
}

/// The element's own fill and border.
fn push_own_paint(el: &El, frame: Frame, scene: &mut Scene) {
    let backdrop = matches!(el.style.position, Position::Backdrop { .. });
    scene.rects.push(RectPrimitive {
        rect: frame.rect,
        radius: el.style.radius,
        radii: el.style.radii,
        fill: el.style.fill.unwrap_or(Color::TRANSPARENT),
        border_width: el.style.border_width,
        border_color: el.style.border.unwrap_or(Color::TRANSPARENT),
        backdrop,
        glass: el.style.glass && !backdrop,
        clip: frame.clip.rect,
        clip_round: frame.clip.round,
        layer: frame.layer,
    });
    if el.style.blink {
        mark_blinker(scene);
    }
    if el.style.fade_fill
        && let (Some(key), Some(last)) = (&el.key, scene.rects.len().checked_sub(1))
    {
        scene.fadables.push((last as u32, Arc::clone(key)));
    }
    if el.style.pulse != 0
        && let Some(last) = scene.rects.len().checked_sub(1)
    {
        if el.style.pulse_wave {
            scene.wave_pulsers.push((last as u32, el.style.pulse));
        } else if el.style.pulse_stepped {
            scene.step_pulsers.push((last as u32, el.style.pulse));
        } else {
            scene.pulsers.push((last as u32, el.style.pulse));
        }
    }
    if let Some(highlight) = el.style.sweep
        && let Some(base) = scene.rects.last()
    {
        let first = scene.rects.len() as u32;
        let base = base.clone();
        for _ in 0..SWEEP_LAYERS {
            let mut strip = base.clone();
            strip.fill = Color::TRANSPARENT;
            strip.clip = None;
            strip.clip_round = None;
            scene.rects.push(strip);
        }
        scene.sweeps.push(Sweep {
            first,
            rect: frame.rect,
            radius: el.style.radius,
            radii: el.style.radii,
            clip: frame.clip.rect,
            layer: frame.layer,
            highlight,
        });
    }
}

/// Register the rect just pushed as a blinking caret.
pub(super) fn mark_blinker(scene: &mut Scene) {
    if let Some(last) = scene.rects.len().checked_sub(1) {
        scene.blinkers.push(last as u32);
    }
}

/// A hit target for keyed, interactive or focusable elements. Returns its
/// index in `scene.hits`.
fn push_hit(el: &El, frame: Frame, scene: &mut Scene) -> Option<u32> {
    let access_tree = matches!(el.kind, NodeKind::AccessTree(_));
    if access_tree {
        scene.has_access_tree = true;
    }
    if !access_tree
        && el.key.is_none()
        && el.handlers.is_empty()
        && !el.focusable
        && !el.style.modeless
    {
        return None;
    }
    // The flag follows the hit parent chain, so a whole region needs it only on its root.
    let modeless = el.style.modeless
        || frame
            .parent
            .and_then(|at| scene.hits.get(at as usize))
            .is_some_and(|hit| hit.modeless);
    let hit_rect = frame
        .clip
        .rect
        .map(|c| clip_intersection(frame.rect, c))
        .unwrap_or(frame.rect);
    if hit_rect.w > 0.0 && hit_rect.h > 0.0 {
        let key = el.key.clone().or_else(|| {
            access_tree.then(|| Arc::from(format!("access-tree-{}", scene.hits.len())))
        });
        scene.hits.push(HitTarget {
            key,
            rect: hit_rect,
            shape: frame.rect,
            radii: el.style.corner_radii(),
            outline: el.style.outline_inset.map(|[x, y]| {
                Rect::new(
                    frame.rect.x + x,
                    frame.rect.y + y,
                    (frame.rect.w - 2.0 * x).max(0.0),
                    (frame.rect.h - 2.0 * y).max(0.0),
                )
            }),
            press: el.handlers.iter().any(|h| h.kind == HandlerKind::Press),
            focusable: el.focusable,
            role: el.role.clone(),
            label: el.label.clone(),
            checked: el.checked,
            layer: frame.layer,
            clip: frame.clip.rect,
            clip_round: frame.clip.round,
            parent: frame.parent,
            access: el.access.clone(),
            access_tree,
            modeless,
            control: el.style.control,
        });
        return Some((scene.hits.len() - 1) as u32);
    }
    None
}

fn push_text(el: &El, spec: &TextSpec, frame: Frame, cx: &LayoutCx<'_>, scene: &mut Scene) {
    let inner = frame.rect.inset(el.style.padding);
    let mut content = cx.text_pool.borrow_mut().pop().unwrap_or_default();
    content.clear();
    content.push_str(&spec.content);
    scene.texts.push(TextPrimitive {
        rect: inner,
        content,
        size: spec.size,
        color: spec.color,
        mono: spec.mono,
        no_ligatures: spec.no_ligatures,
        family: spec.family.clone(),
        weight: spec.weight,
        italic: spec.italic,
        wrap: spec.wrap,
        max_lines: spec.max_lines,
        ellipsis: spec.ellipsis,
        ink_slack: frame.slack,
        clip: frame.clip.rect.map(|c| clip_intersection(inner, c)),
        clip_round: frame.clip.round,
        layer: frame.layer,
    });
    if let Some(highlight) = el.style.shimmer {
        push_shimmer(scene, inner, highlight, spec.size);
    }
    if cx.trace {
        tree_prefix(scene, frame.depth);
        let _ = write!(&mut scene.tree, "Text {:?}", spec.content);
        write_node_meta(el, &mut scene.tree);
        tree_rect(scene, frame.rect);
    }
}

/// Three overlay copies of the text just pushed, in rising mixes of `highlight`, each clipped away
/// until the runtime moves its band over the text.
fn push_shimmer(scene: &mut Scene, area: Rect, highlight: Color, size: f32) {
    let Some(base) = scene.texts.last().cloned() else {
        return;
    };
    let first = scene.texts.len() as u32;
    for layer in 0..SHIMMER_LAYERS {
        let share = (layer + 1) as f32 / SHIMMER_LAYERS as f32;
        let mut copy = base.clone();
        copy.color = mix_color(base.color, highlight, share);
        copy.clip = Some(Rect::new(area.x, area.y, 0.0, 0.0));
        scene.texts.push(copy);
    }
    scene.shimmers.push(Shimmer {
        first,
        area,
        clip: base.clip,
        size,
    });
}

fn mix_color(from: Color, to: Color, t: f32) -> Color {
    let ch = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    Color::rgba(
        ch(from.r, to.r),
        ch(from.g, to.g),
        ch(from.b, to.b),
        ch(from.a, to.a),
    )
}

fn push_icon(el: &El, spec: &IconSpec, frame: Frame, cx: &LayoutCx<'_>, scene: &mut Scene) {
    let inner = frame.rect.inset(el.style.padding);
    // A turning icon leaves its box at the corners: only the inherited clip bounds it.
    let turns = el.style.spin != 0 || el.style.rotation != 0.0 || el.style.ease_rotation;
    let icon_clip = if turns {
        frame.clip.rect
    } else {
        Some(
            frame
                .clip
                .rect
                .map(|c| clip_intersection(inner, c))
                .unwrap_or(inner),
        )
    };
    scene.icons.push(IconPrimitive {
        rect: inner,
        source: spec.source,
        color: spec.color,
        clip: icon_clip,
        clip_round: frame.clip.round,
        layer: frame.layer,
        rotation: el.style.rotation,
    });
    if el.style.spin != 0
        && let Some(last) = scene.icons.len().checked_sub(1)
    {
        scene.spinners.push((last as u32, el.style.spin));
    }
    if el.style.ease_rotation
        && let (Some(key), Some(last)) = (&el.key, scene.icons.len().checked_sub(1))
    {
        scene.turners.push((last as u32, Arc::clone(key)));
    }
    if cx.trace {
        tree_prefix(scene, frame.depth);
        let mut preview_end = spec.source.len();
        for (count, (index, _)) in spec.source.char_indices().enumerate() {
            if count == 24 {
                preview_end = index;
                break;
            }
        }
        let _ = write!(&mut scene.tree, "Icon \"{}\"", &spec.source[..preview_end]);
        write_node_meta(el, &mut scene.tree);
        tree_rect(scene, frame.rect);
    }
}

fn push_image(
    el: &El,
    image: &Arc<crate::image::Image>,
    frame: Frame,
    cx: &LayoutCx<'_>,
    scene: &mut Scene,
) {
    let inner = frame.rect.inset(el.style.padding);
    scene.images.push(ImagePrimitive {
        rect: inner,
        image: Arc::clone(image),
        clip: frame.clip.rect.map(|c| clip_intersection(inner, c)),
        clip_round: frame.clip.round,
        layer: frame.layer,
    });
    if cx.trace {
        tree_prefix(scene, frame.depth);
        let _ = write!(
            &mut scene.tree,
            "Image {}x{}",
            image.width(),
            image.height()
        );
        write_node_meta(el, &mut scene.tree);
        tree_rect(scene, frame.rect);
    }
}

fn push_divider(el: &El, frame: Frame, cx: &LayoutCx<'_>, scene: &mut Scene) {
    let rect = frame.rect;
    let line = Rect::new(rect.x, rect.y + (rect.h * 0.5).floor(), rect.w, 1.0);
    scene.rects.push(RectPrimitive {
        rect: line,
        radius: 0.0,
        radii: None,
        fill: el.style.fill.unwrap_or(Color::rgba(148, 163, 184, 60)),
        border_width: 0.0,
        border_color: Color::TRANSPARENT,
        backdrop: false,
        glass: false,
        clip: frame.clip.rect,
        clip_round: frame.clip.round,
        layer: frame.layer,
    });
    if cx.trace {
        tree_prefix(scene, frame.depth);
        scene.tree.push_str("Divider");
        write_node_meta(el, &mut scene.tree);
        tree_rect(scene, rect);
    }
}

fn layout_container(el: &El, frame: Frame, cx: &LayoutCx<'_>, scene: &mut Scene) {
    let Frame {
        rect,
        depth,
        clip,
        layer,
        parent,
        ..
    } = frame;
    let descend = depth < MAX_TREE_DEPTH;
    if cx.trace {
        tree_prefix(scene, depth);
        scene.tree.push_str("Container");
        write_node_meta(el, &mut scene.tree);
        tree_rect(scene, rect);
    }
    let collapsing = el.style.collapse.is_some()
        && el
            .key
            .as_deref()
            .and_then(|key| (cx.lookup_collapse)(key))
            .is_some_and(|progress| progress < 0.999);
    let child_clip = if el.style.clip_children || collapsing {
        ClipState {
            rect: Some(
                clip.rect
                    .map(|c| clip_intersection(c, rect))
                    .unwrap_or(rect),
            ),
            round: own_round(el, rect).or(clip.round),
        }
    } else {
        clip
    };
    if !descend {
        if !el.children.is_empty() {
            report_depth_truncation();
        }
        return;
    }
    if el.style.overflow_x == Overflow::Scroll {
        let requested = el.key.as_deref().map_or(0.0, |key| (cx.lookup_scroll)(key));
        let laid = scroll_layout(el, rect, requested);
        let mut region = laid.region;
        region.layer = layer;
        region.clip = clip.rect;
        region.clip_round = clip.round;
        let port_clip = ClipState {
            rect: Some(
                clip.rect
                    .map(|c| clip_intersection(c, region.port))
                    .unwrap_or(region.port),
            ),
            round: child_clip.round,
        };
        scene.scrolls.push(region);
        let below = Inherit {
            depth,
            clip: port_clip,
            layer,
            parent,
            slack: 0.0,
        };
        flow::layout_children(el, rect, laid.content, below, cx, scene);
        return;
    }
    let below = Inherit {
        depth,
        clip: child_clip,
        layer,
        parent,
        slack: 0.0,
    };
    flow::layout_children(el, rect, rect.inset(el.style.padding), below, cx, scene);
}

/// Rounded outline of `el` when it clips with `clip_rounded` and has a
/// non-zero radius.
fn own_round(el: &El, rect: Rect) -> Option<RoundedClip> {
    if !el.style.clip_round {
        return None;
    }
    let radii = el.style.corner_radii();
    radii
        .iter()
        .any(|r| r.is_finite() && *r > 0.0)
        .then_some(RoundedClip { rect, radii })
}

fn write_node_meta(el: &El, out: &mut String) {
    if let Some(key) = &el.key {
        let _ = write!(out, " key={key}");
    }
    if let Some(role) = &el.role {
        let _ = write!(out, " role={role}");
    }
    if let Some(label) = &el.label {
        let _ = write!(out, " label={label:?}");
    }
    if let Some(checked) = el.checked {
        let _ = write!(out, " checked={checked}");
    }
    if el.focusable {
        out.push_str(" focusable");
    }
    if el.handlers.iter().any(|h| h.kind == HandlerKind::Press) {
        out.push_str(" on_press");
    }
}

fn tree_prefix(scene: &mut Scene, depth: usize) {
    for _ in 0..depth {
        scene.tree.push_str("  ");
    }
}

fn tree_rect(scene: &mut Scene, rect: Rect) {
    let _ = writeln!(
        scene.tree,
        " [{:.0},{:.0} {:.0}x{:.0}]",
        rect.x, rect.y, rect.w, rect.h
    );
}
