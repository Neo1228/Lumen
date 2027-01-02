//! Sizing and placement of one element's children: flow (flex-like) children,
//! absolute/backdrop children and anchored popovers.

use super::{Inherit, LayoutCx, layout_node};
use crate::el::{El, NodeKind};
use crate::geometry::{Align, Direction, Justify, Position, Rect, Size};
use crate::style::TextSpec;
use lumen_input::spans::{self, Count};

pub(super) fn layout_children(
    el: &El,
    outer: Rect,
    inner: Rect,
    below: Inherit,
    cx: &LayoutCx<'_>,
    scene: &mut crate::scene::Scene,
) {
    if el.children.is_empty() {
        return;
    }
    let child_ctx = Inherit {
        depth: below.depth + 1,
        ..below
    };
    for child in &el.children {
        if let Position::Backdrop { mut x, mut y } = child.style.position {
            if let Some(key) = &child.key
                && let Some([ox, oy]) = (cx.lookup_motion)(key)
            {
                x = ox;
                y = oy;
            }
            let (w, h) = positioned_size(child, inner);
            let rect = Rect::new(inner.x + x, inner.y + y, w, h);
            layout_node(child, rect, child_ctx, cx, scene);
        }
    }
    layout_flow(el, inner, child_ctx, cx, scene);
    for child in &el.children {
        match child.style.position {
            Position::Absolute { mut x, y } => {
                let mut target_y = y;
                if let Some(key) = &child.key
                    && let Some([ox, oy]) = (cx.lookup_motion)(key)
                {
                    x = ox;
                    target_y = oy;
                }
                let (w, h) = positioned_size(child, inner);
                let rect = Rect::new(inner.x + x, inner.y + target_y, w, h);
                layout_node(child, rect, child_ctx, cx, scene);
            }
            Position::Anchored(anchor) => {
                let (w, h) = positioned_size(child, inner);
                let (x, y) = anchor.place(outer, (w, h), cx.viewport);
                layout_node(child, Rect::new(x, y, w, h), child_ctx, cx, scene);
            }
            Position::Flow | Position::Backdrop { .. } => {}
        }
    }
}

fn is_flow(child: &El) -> bool {
    matches!(child.style.position, Position::Flow)
}

fn main_size(spec: (Size, Size), row: bool) -> Size {
    if row { spec.0 } else { spec.1 }
}

fn layout_flow(
    el: &El,
    inner: Rect,
    ctx: Inherit,
    cx: &LayoutCx<'_>,
    scene: &mut crate::scene::Scene,
) {
    let row = el.style.direction == Direction::Row;
    let flow_count = el.children.iter().filter(|c| is_flow(c)).count();
    let gap_total = el.style.gap * (flow_count.saturating_sub(1)) as f32;
    let main_available = (if row { inner.w } else { inner.h }) - gap_total;
    let mut fixed_sum = 0.0_f32;
    let mut grow_sum = 0.0_f32;
    let mut limited_grow = false;
    for child in el.children.iter().filter(|c| is_flow(c)) {
        let spec = (child.style.width, child.style.height);
        if let Size::Grow(weight) = main_size(spec, row) {
            grow_sum += weight.max(0.0);
            limited_grow |= main_limits(child, row) != (None, None);
        } else {
            let (w, h) = flow_size(child, inner, row, 0.0, cx);
            fixed_sum += if row { w } else { h };
        }
    }
    let remaining = (main_available - fixed_sum).max(0.0);
    let grants = limited_grow.then(|| distribute(el, row, remaining));
    let justify_offset = if grow_sum > 0.0 {
        0.0
    } else {
        match el.style.justify {
            Justify::Start => 0.0,
            // Whole pixels: a half-pixel edge blurs every hairline inside.
            Justify::Center => (remaining * 0.5).floor(),
            Justify::End => remaining,
        }
    };
    let mut cursor = (if row { inner.x } else { inner.y }) + justify_offset;
    let mut grow_index = 0_usize;
    for child in el.children.iter().filter(|c| is_flow(c)) {
        let spec = (child.style.width, child.style.height);
        let grown = if let Size::Grow(weight) = main_size(spec, row) {
            let granted = match &grants {
                Some(grants) => grants[grow_index],
                None if grow_sum > 0.0 => remaining * (weight.max(0.0) / grow_sum),
                None => 0.0,
            };
            grow_index += 1;
            granted
        } else {
            0.0
        };
        let (w, h) = flow_size(child, inner, row, grown, cx);
        let (mut main, cross) = if row { (w, h) } else { (h, w) };
        // A weighted split ends each share on a whole pixel; the rounding carries into the next.
        if grown > 0.0 {
            main = ((cursor + main).round() - cursor).max(0.0);
        }
        let cross_available = (if row { inner.h } else { inner.w }).max(0.0);
        let cross_offset = match el.style.align {
            Align::Start => 0.0,
            Align::Center => ((cross_available - cross) * 0.5).floor().max(0.0),
            Align::End => (cross_available - cross).max(0.0),
        };
        let rect = if row {
            Rect::new(cursor, inner.y + cross_offset, main, cross)
        } else {
            Rect::new(inner.x + cross_offset, cursor, cross, main)
        };
        let centred = if row {
            flow_count == 1 && el.style.justify == Justify::Center
        } else {
            el.style.align == Align::Center
        };
        // A glyph in an icon-button sized box has no column to keep.
        let slack = if !centred {
            0.0
        } else if row && inner.w <= ICON_BUTTON_W {
            inner.w
        } else {
            MAX_SLACK
        };
        let ctx = Inherit { slack, ..ctx };
        layout_node(child, rect, ctx, cx, scene);
        cursor += main + el.style.gap;
    }
}

/// Widest box of a single-glyph button.
const ICON_BUTTON_W: f32 = 48.0;
/// Spare label width treated as measurement slack rather than a text column.
const MAX_SLACK: f32 = 6.0;

/// `(min, max)` of the main axis.
fn main_limits(child: &El, row: bool) -> (Option<f32>, Option<f32>) {
    let style = &child.style;
    if row {
        (style.min_width, style.max_width)
    } else {
        (style.min_height, style.max_height)
    }
}

fn clamp_limits(value: f32, min: Option<f32>, max: Option<f32>) -> f32 {
    let value = max.map_or(value, |max| value.min(max));
    min.map_or(value, |min| value.max(min))
}

/// Share `remaining` main-axis space among the `Grow` children by weight, then
/// re-share what clamped children give back or take (CSS flex "freeze" loop).
#[inline(never)]
fn distribute(el: &El, row: bool, remaining: f32) -> Vec<f32> {
    struct Item {
        weight: f32,
        min: Option<f32>,
        max: Option<f32>,
        size: f32,
        frozen: bool,
    }
    let mut items: Vec<Item> = el
        .children
        .iter()
        .filter(|c| is_flow(c))
        .filter_map(|child| {
            let Size::Grow(weight) = main_size((child.style.width, child.style.height), row) else {
                return None;
            };
            let (min, max) = main_limits(child, row);
            Some(Item {
                weight: weight.max(0.0),
                min,
                max,
                size: 0.0,
                frozen: false,
            })
        })
        .collect();
    let mut left = remaining;
    loop {
        let live: f32 = items
            .iter()
            .filter(|item| !item.frozen)
            .map(|item| item.weight)
            .sum();
        if live <= 0.0 {
            for item in items.iter_mut().filter(|item| !item.frozen) {
                item.size = clamp_limits(0.0, item.min, item.max);
                item.frozen = true;
            }
            break;
        }
        let mut excess = 0.0_f32;
        let wanted: Vec<f32> = items
            .iter()
            .map(|item| {
                if item.frozen {
                    return item.size;
                }
                let share = left * (item.weight / live);
                let clamped = clamp_limits(share, item.min, item.max);
                excess += clamped - share;
                clamped
            })
            .collect();
        let mut froze_any = false;
        for (item, size) in items.iter_mut().zip(&wanted) {
            if item.frozen {
                continue;
            }
            let share = left * (item.weight / live);
            let violates = (excess > 0.0 && *size > share) || (excess < 0.0 && *size < share);
            if excess == 0.0 {
                item.size = *size;
            } else if violates {
                item.size = *size;
                item.frozen = true;
                froze_any = true;
            }
        }
        if excess == 0.0 {
            break;
        }
        if !froze_any {
            // Cannot happen (a violation is made of violators); stay finite anyway.
            for (item, size) in items.iter_mut().zip(&wanted) {
                item.size = *size;
            }
            break;
        }
        left = remaining
            - items
                .iter()
                .filter(|item| item.frozen)
                .map(|item| item.size)
                .sum::<f32>();
    }
    items.into_iter().map(|item| item.size).collect()
}

/// Width and height of a flow child. `grown` is the main-axis space granted to
/// a `Grow` child. Cross-axis sizes never exceed the parent's content box;
/// main-axis sizes may (the parent then overflows, as before).
fn flow_size(child: &El, inner: Rect, row: bool, grown: f32, cx: &LayoutCx<'_>) -> (f32, f32) {
    let style = &child.style;
    let (avail_w, avail_h) = (inner.w.max(0.0), inner.h.max(0.0));
    let w = match style.width {
        Size::Fixed(v) => cap(v.max(0.0), !row, avail_w),
        Size::Percent(p) => cap((avail_w * p).max(0.0), !row, avail_w),
        Size::Grow(_) if row => grown,
        Size::Grow(_) => avail_w,
        Size::Auto => cap(intrinsic_width(child), !row, avail_w),
    };
    let mut h = match style.height {
        Size::Fixed(v) => cap(v.max(0.0), row, avail_h),
        Size::Percent(p) => cap((avail_h * p).max(0.0), row, avail_h),
        Size::Grow(_) if row => avail_h,
        Size::Grow(_) => grown,
        Size::Auto => cap(intrinsic_height(child, Some(w)), row, avail_h),
    };
    if style.collapse.is_some()
        && let Some(key) = child.key.as_deref()
        && let Some(progress) = (cx.lookup_collapse)(key)
    {
        let full = match style.height {
            Size::Fixed(v) => v.max(0.0),
            Size::Percent(p) => (avail_h * p).max(0.0),
            _ => natural_flow_height(child, Some(w)),
        };
        h = full * progress.clamp(0.0, 1.0);
        if row {
            h = h.min(avail_h);
        }
    }
    constrain(child, w, h)
}

/// Natural height of a collapsible's content: a column sums its fixed-height children (auto
/// children measure intrinsically), a row takes its tallest child, plus padding and gaps.
pub(crate) fn natural_flow_height(el: &El, width_hint: Option<f32>) -> f32 {
    let inner_w = width_hint.map(|w| (w - el.style.padding.left - el.style.padding.right).max(1.0));
    let height_of = |child: &El| -> f32 {
        match child.style.height {
            Size::Fixed(v) => v.max(0.0),
            Size::Percent(_) => 0.0,
            Size::Grow(_) => 0.0,
            Size::Auto => match &child.kind {
                NodeKind::Container => natural_flow_height(child, inner_w),
                _ => intrinsic_height(child, None),
            },
        }
    };
    let mut count = 0usize;
    let mut main = 0.0_f32;
    let mut cross = 0.0_f32;
    let row = el.style.direction == Direction::Row;
    for child in el.children.iter().filter(|c| is_flow(c)) {
        let h = height_of(child);
        if row {
            cross = cross.max(h);
        } else {
            main += h;
        }
        count += 1;
    }
    if count == 0 {
        return el.style.padding.top + el.style.padding.bottom;
    }
    if row {
        cross + el.style.padding.top + el.style.padding.bottom
    } else {
        main + el.style.gap * (count - 1) as f32 + el.style.padding.top + el.style.padding.bottom
    }
}

/// Limit `value` to `available` on the cross axis only.
fn cap(value: f32, is_cross: bool, available: f32) -> f32 {
    if is_cross {
        value.min(available)
    } else {
        value
    }
}

/// Size of an absolute, backdrop or anchored child (not limited by the box).
fn positioned_size(child: &El, inner: Rect) -> (f32, f32) {
    let style = &child.style;
    let w = match style.width {
        Size::Fixed(v) => v.max(0.0),
        Size::Percent(p) => (inner.w * p).max(0.0),
        Size::Grow(_) => inner.w.max(0.0),
        Size::Auto => intrinsic_width(child).max(0.0),
    };
    let h = match style.height {
        Size::Fixed(v) => v.max(0.0),
        Size::Percent(p) => (inner.h * p).max(0.0),
        Size::Grow(_) => inner.h.max(0.0),
        Size::Auto => intrinsic_height(child, Some(w)).max(0.0),
    };
    constrain(child, w, h)
}

/// Derive the `Auto` axis from the aspect ratio, then apply min/max.
fn constrain(child: &El, mut w: f32, mut h: f32) -> (f32, f32) {
    let style = &child.style;
    if let Some(ratio) = style.aspect_ratio.filter(|r| r.is_finite() && *r > 0.0) {
        match (style.width, style.height) {
            (_, Size::Auto) => h = w / ratio,
            (Size::Auto, _) => w = h * ratio,
            _ => {}
        }
    }
    (
        clamp_limits(w, style.min_width, style.max_width),
        clamp_limits(h, style.min_height, style.max_height),
    )
}

#[cfg(test)]
pub(crate) fn intrinsic_size(el: &El) -> (f32, f32) {
    (intrinsic_width(el), intrinsic_height(el, None))
}

// Width and height are separate walks: layout asks for one axis at a time, and computing both
// would measure every label in a subtree only to drop the width, or walk a fixed-size child.

/// Natural width of `el`.
pub(crate) fn intrinsic_width(el: &El) -> f32 {
    intrinsic_width_in(el, None)
}

/// Natural width of `el`; a wrapping text is no wider than a known `width_hint`.
fn intrinsic_width_in(el: &El, width_hint: Option<f32>) -> f32 {
    spans::count(Count::Sized);
    match &el.kind {
        NodeKind::Text(spec) => {
            let natural = natural_width(spec);
            match width_hint {
                Some(width) if spec.wrap => natural.min(width.max(1.0)),
                _ => natural,
            }
        }
        NodeKind::Input(_) => 200.0,
        NodeKind::Image(image) => image.width() as f32,
        NodeKind::Icon(_) => 15.0,
        NodeKind::Divider => 1.0,
        NodeKind::Container | NodeKind::AccessTree(_) => {
            natural_flow_extent(el, width_hint, Direction::Row)
        }
    }
}

/// Natural height of `el`. A wrapping text with a known `width_hint` is as high
/// as its wrapped lines.
fn intrinsic_height(el: &El, width_hint: Option<f32>) -> f32 {
    spans::count(Count::Sized);
    match &el.kind {
        NodeKind::Text(spec) => {
            let line_height = crate::scale::line_height(spec.size);
            let lines = match width_hint {
                Some(width) if spec.wrap => wrapped_line_count(spec, width),
                _ => spec.content.split('\n').count().max(1),
            };
            line_height * lines as f32
        }
        NodeKind::Input(spec) => crate::scale::line_height(spec.size) + 12.0,
        NodeKind::Image(image) => image.height() as f32,
        NodeKind::Icon(_) => 15.0,
        NodeKind::Divider => 1.0,
        NodeKind::Container | NodeKind::AccessTree(_) => {
            natural_flow_extent(el, width_hint, Direction::Column)
        }
    }
}

/// Natural width (`axis` = [`Direction::Row`]) or height (`Column`) of a container, which lays
/// its flow children out: along its own direction they add up with the gaps, across it the
/// largest wins (fixed sizes win; nested auto sizes recurse).
fn natural_flow_extent(el: &El, width_hint: Option<f32>, axis: Direction) -> f32 {
    let horizontal = axis == Direction::Row;
    let along = el.style.direction == axis;
    let inner = width_hint.map(|w| (w - el.style.padding.left - el.style.padding.right).max(1.0));
    let mut extent = 0.0_f32;
    let mut count = 0_usize;
    for child in el.children.iter().filter(|c| is_flow(c)) {
        let size = if horizontal {
            match child.style.width {
                Size::Fixed(v) => v.max(0.0),
                Size::Percent(p) => inner.unwrap_or(0.0) * p,
                Size::Grow(_) | Size::Auto => intrinsic_width_in(child, inner),
            }
        } else {
            match child.style.height {
                Size::Fixed(v) => v.max(0.0),
                Size::Percent(p) => inner.map_or(0.0, |hint| hint * p),
                Size::Grow(_) | Size::Auto => intrinsic_height(child, inner),
            }
        };
        extent = if along {
            extent + size
        } else {
            extent.max(size)
        };
        count += 1;
    }
    if along {
        extent += el.style.gap * count.saturating_sub(1) as f32;
    }
    extent
        + if horizontal {
            el.style.padding.left + el.style.padding.right
        } else {
            el.style.padding.top + el.style.padding.bottom
        }
}

/// The host's measure of one line in the face `spec` draws with.
fn measure_line(spec: &TextSpec, text: &str) -> f32 {
    let weight = spec.weight.value();
    match spec.family.as_deref() {
        Some(family) => {
            lumen_input::measure_text_family(text, spec.size, spec.mono, weight, family)
        }
        None => lumen_input::measure_text_weight(text, spec.size, spec.mono, weight),
    }
}

/// Natural width of a text run: the measured advance on whole pixels, so the box a label
/// reports is the box its glyphs fill and neighbours sit at the styled gap from them.
fn natural_width(spec: &TextSpec) -> f32 {
    // Without a font engine, count terminal cells so wide scripts still get room.
    if !lumen_input::has_text_measure() {
        let cells = spec
            .content
            .split('\n')
            .map(|line| unicode_width::UnicodeWidthStr::width(line.trim_end_matches('\r')))
            .max()
            .unwrap_or(0);
        return (cells as f32 * spec.size * 0.58 + 2.0).max(1.0);
    }
    spec.content
        .split('\n')
        .map(|line| measure_line(spec, line.strip_suffix('\r').unwrap_or(line)))
        .fold(0.0_f32, f32::max)
        .ceil()
        .max(1.0)
}

/// Greedy word wrap with the host's text measure: lines `spec` needs in
/// `width` px (at most `max_lines` when set). A word wider than the box is
/// split across lines.
fn wrapped_line_count(spec: &TextSpec, width: f32) -> usize {
    let width = width.max(1.0);
    let measure = |text: &str| measure_line(spec, text);
    let space = measure(" ");
    let mut lines = 0_usize;
    for paragraph in spec.content.split('\n') {
        let paragraph = paragraph.strip_suffix('\r').unwrap_or(paragraph);
        let mut count = 1_usize;
        let mut used = 0.0_f32;
        for word in paragraph.split(' ').filter(|word| !word.is_empty()) {
            let size = measure(word);
            if size > width {
                let pieces = (size / width).ceil() as usize;
                count += pieces - 1 + usize::from(used > 0.0);
                used = size - (pieces - 1) as f32 * width;
            } else if used == 0.0 {
                used = size;
            } else if used + space + size <= width {
                used += space + size;
            } else {
                count += 1;
                used = size;
            }
        }
        lines += count;
    }
    match spec.max_lines {
        0 => lines,
        limit => lines.min(usize::from(limit)),
    }
}
