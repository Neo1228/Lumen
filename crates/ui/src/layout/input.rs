//! Layout of a [`crate::El::text_input`]: selection, text, composition
//! underline and caret, scrolled so the caret stays visible.

use std::fmt::Write as _;
use std::sync::Arc;

use super::{Frame, LayoutCx, clip_intersection};
use crate::access::AccessInfo;
use crate::el::{El, InputSpec};
use crate::geometry::{Color, Rect};
use crate::scene::{InputRegion, RectPrimitive, Scene, TextPrimitive};
use crate::text_field::TextField;

/// What the runtime knows about one text input.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FieldRender<'a> {
    pub(crate) field: &'a TextField,
    /// Scroll offset requested (from last frame / the caret-visibility pass).
    pub(crate) scroll_x: f32,
    pub(crate) focused: bool,
    /// Where a dragged text would land (drawn as a caret).
    pub(crate) drop_caret: Option<usize>,
}

/// What one input shows this frame. The text is borrowed from the field (or the
/// view spec) unless an IME composition has to be spliced in, so laying out an
/// input does not allocate its text every frame.
struct View<'a> {
    shown: std::borrow::Cow<'a, str>,
    preedit: Option<std::ops::Range<usize>>,
    caret_at: usize,
    selection: Option<std::ops::Range<usize>>,
    requested: f32,
    focused: bool,
    drop: Option<usize>,
}

impl<'a> View<'a> {
    fn of(render: Option<&FieldRender<'a>>, spec: &'a InputSpec) -> Self {
        let Some(r) = render else {
            return Self {
                shown: std::borrow::Cow::Borrowed(&spec.value),
                preedit: None,
                caret_at: spec.value.len(),
                selection: None,
                requested: 0.0,
                focused: false,
                drop: None,
            };
        };
        let (shown, preedit) = if r.field.preedit().is_some() {
            let (text, range) = r.field.composed();
            (std::borrow::Cow::Owned(text), range)
        } else {
            (std::borrow::Cow::Borrowed(r.field.text()), None)
        };
        let selection = (r.field.has_selection() && preedit.is_none()).then(|| r.field.selection());
        Self {
            shown,
            preedit,
            caret_at: r.field.composed_caret(),
            selection,
            requested: r.scroll_x,
            focused: r.focused,
            drop: r.drop_caret,
        }
    }
}

/// The horizontal scroll: the requested one, clamped, moved just far enough
/// to show the caret while the input has focus.
fn scroll_for(requested: f32, focused: bool, (total, caret_x): (f32, f32), width: f32) -> f32 {
    let max_scroll = (total + 2.0 - width).max(0.0);
    let mut scroll = if requested.is_finite() {
        requested.clamp(0.0, max_scroll)
    } else {
        0.0
    };
    if focused {
        if caret_x < scroll {
            scroll = caret_x;
        } else if caret_x + 1.0 > scroll + width {
            scroll = caret_x + 1.0 - width;
        }
        scroll = scroll.clamp(0.0, max_scroll);
    }
    scroll
}

/// The 1px caret at `x`, and how far it leans left of the text: before the first character it
/// stands beside it, not on top of its ink. Text advances are fractional, so it sits on the
/// half-pixel grid.
fn caret_rect((caret_at, scroll): (usize, f32), x: f32, top: f32, line: f32) -> (Rect, f32) {
    let lead = if caret_at == 0 && scroll <= 0.0 {
        1.0
    } else {
        0.0
    };
    let left = ((x - lead) * 2.0).round() / 2.0;
    (Rect::new(left, top, 1.0, line), lead)
}

pub(super) fn push_input(
    el: &El,
    spec: &InputSpec,
    frame: Frame,
    hit: Option<u32>,
    cx: &LayoutCx<'_>,
    scene: &mut Scene,
) {
    let inner = frame.rect.inset(el.style.padding);
    let line = crate::scale::line_height(spec.size);
    let bold = spec.weight.value() >= 600;
    let measure = |text: &str| lumen_input::measure_text(text, spec.size, spec.mono, bold);
    let render = el.key.as_deref().and_then(|key| (cx.lookup_field)(key));

    let View {
        shown,
        preedit,
        caret_at,
        selection,
        requested,
        focused,
        drop,
    } = View::of(render.as_ref(), spec);
    let shown_w = measure(&shown);
    let total = if shown.is_empty() {
        measure(&spec.placeholder)
    } else {
        shown_w
    };
    let caret_x = measure(&shown[..caret_at.min(shown.len())]);
    let scroll = scroll_for(requested, focused, (shown_w, caret_x), inner.w);

    let top = inner.y + ((inner.h - line) * 0.5).max(0.0);
    let origin = inner.x - scroll;
    let clip = frame
        .clip
        .rect
        .map_or(inner, |outer| clip_intersection(inner, outer));
    let solid = |rect: Rect, fill: Color| RectPrimitive {
        rect,
        radius: 0.0,
        radii: None,
        fill,
        border_width: 0.0,
        border_color: Color::TRANSPARENT,
        backdrop: false,
        glass: false,
        clip: Some(clip),
        clip_round: frame.clip.round,
        layer: frame.layer,
    };
    let x_of = |offset: usize| origin + measure(&shown[..offset.min(shown.len())]);

    if let Some(range) = &selection {
        let (x0, x1) = (x_of(range.start), x_of(range.end));
        scene.rects.push(solid(
            Rect::new(x0, top, x1 - x0, line),
            spec.selection_color,
        ));
    }
    let mut content = cx.text_pool.borrow_mut().pop().unwrap_or_default();
    content.clear();
    let placeholder = shown.is_empty();
    content.push_str(if placeholder {
        &spec.placeholder
    } else {
        &shown
    });
    scene.texts.push(TextPrimitive {
        rect: Rect::new(origin, top, total.max(1.0) + 4.0, line),
        content,
        size: spec.size,
        color: if placeholder {
            spec.placeholder_color
        } else {
            spec.color
        },
        mono: spec.mono,
        no_ligatures: spec.mono,
        family: None,
        weight: spec.weight,
        italic: false,
        wrap: false,
        max_lines: 0,
        ellipsis: false,
        ink_slack: 0.0,
        clip: Some(clip),
        clip_round: frame.clip.round,
        layer: frame.layer,
    });
    let mut preedit_rect = None;
    if let Some(range) = &preedit {
        let (x0, x1) = (x_of(range.start), x_of(range.end));
        let base = Rect::new(x0, top + line - 2.0, x1 - x0, 1.0);
        scene.rects.push(solid(base, spec.color));
        preedit_rect = Some(Rect::new(x0, top, x1 - x0, line));
        // The segment the IME marks as converting gets a heavier line.
        if let Some((from, to)) = render.as_ref().and_then(|r| r.field.preedit()?.cursor)
            && from < to
        {
            let (a, b) = (x_of(range.start + from), x_of(range.start + to));
            scene.rects.push(solid(
                Rect::new(a, top + line - 3.0, b - a, 2.0),
                spec.color,
            ));
        }
    }
    let (caret, lead) = caret_rect((caret_at, scroll), origin + caret_x, top, line);
    if focused && selection.is_none() {
        // Always laid out and marked: the runtime shows and hides it on the blink clock.
        let mut bar = solid(caret, spec.color);
        bar.clip = Some(Rect::new(clip.x - lead, clip.y, clip.w + lead, clip.h));
        scene.rects.push(bar);
        super::mark_blinker(scene);
    }
    if let Some(offset) = drop {
        scene
            .rects
            .push(solid(Rect::new(x_of(offset), top, 1.0, line), spec.color));
    }
    scene.inputs.push(InputRegion {
        key: el.key.clone(),
        rect: inner,
        scroll_x: scroll,
        caret,
        preedit: preedit_rect,
        size: spec.size,
        mono: spec.mono,
        bold,
        layer: frame.layer,
    });

    annotate(spec, frame, hit, render.as_ref(), &shown, cx, scene);
}

/// The accessibility facts of the hit target (label fallback, value,
/// selection) and the debug tree line.
fn annotate(
    spec: &InputSpec,
    frame: Frame,
    hit: Option<u32>,
    render: Option<&FieldRender<'_>>,
    shown: &str,
    cx: &LayoutCx<'_>,
    scene: &mut Scene,
) {
    if let Some(index) = hit {
        let hit = &mut scene.hits[index as usize];
        if hit.label.is_none() && !spec.placeholder.is_empty() {
            hit.label = Some(Arc::from(spec.placeholder.as_str()));
        }
        let (value, anchor, focus) = match render {
            Some(r) => (r.field.text().to_owned(), r.field.anchor(), r.field.caret()),
            None => (spec.value.clone(), spec.value.len(), spec.value.len()),
        };
        hit.access = Some(Arc::new(
            AccessInfo::default()
                .with_value(value)
                .with_selection(anchor, focus),
        ));
    }
    if cx.trace {
        for _ in 0..frame.depth {
            scene.tree.push_str("  ");
        }
        let _ = writeln!(
            scene.tree,
            "Input {:?} [{:.0},{:.0} {:.0}x{:.0}]",
            shown, frame.rect.x, frame.rect.y, frame.rect.w, frame.rect.h
        );
    }
}
