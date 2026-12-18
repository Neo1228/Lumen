//! Horizontal scroll containers (`overflow-x: auto`) and rounded clip shapes.
//!
//! A scroll container clips its children to its own box, lays them out in a
//! content box that may be wider than the viewport, and shifts that content
//! box left by a per-element offset the [`crate::Runtime`] stores by key. The
//! container reports a [`ScrollRegion`] per frame so the runtime and hosts can
//! route wheel / keyboard / scrollbar input and paint the thumb.

use crate::el::{El, MAX_TREE_DEPTH, NodeKind};
use crate::geometry::{Color, Direction, Edges, Position, Rect, Size};
use crate::layout::intrinsic_size;

/// Whether a container scrolls its content on the x axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Overflow {
    /// Content paints past the box (the historic behaviour).
    #[default]
    Visible,
    /// `overflow-x: auto`: clip to the box, scroll when content is wider.
    Scroll,
}

/// Horizontal scrollbar geometry and colours: a 12 px track with a
/// square thumb inset 3 px on every side (6 px visible), minimum length 28 px.
/// A colour left as `None` derives from the theme at paint time: `muted` at
/// 28 % at rest, 48 % while the pointer is over the thumb, `text` at 36 %
/// while dragging.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarStyle {
    /// Track height in px (the strip reserved at the bottom of the box).
    pub thickness: f32,
    /// Transparent border between the track edge and the visible thumb.
    pub inset: f32,
    /// Minimum thumb length along the track, border included.
    pub min_thumb: f32,
    /// Visible thumb corner radius.
    pub radius: f32,
    /// Paint the track over the content instead of reserving a strip for it.
    pub overlay: bool,
    pub color: Option<Color>,
    pub hover_color: Option<Color>,
    pub active_color: Option<Color>,
}

impl Default for ScrollbarStyle {
    fn default() -> Self {
        Self {
            thickness: 12.0,
            inset: 3.0,
            min_thumb: 28.0,
            radius: 0.0,
            overlay: false,
            color: None,
            hover_color: None,
            active_color: None,
        }
    }
}

/// A rounded clip shape: the clipping element's own rect and per-corner radii
/// `[tl, tr, br, bl]` (raw, CSS rules apply when resolved).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoundedClip {
    pub rect: Rect,
    pub radii: [f32; 4],
}

impl RoundedClip {
    /// Radii resolved against the rect (invalid entries 0, CSS overflow rule).
    #[must_use]
    pub fn resolved_radii(&self) -> [f32; 4] {
        resolve_corner_radii(self.radii, self.rect.w, self.rect.h)
    }

    /// True when the point lies inside the rounded shape.
    #[must_use]
    pub fn contains(&self, x: f32, y: f32) -> bool {
        if !self.rect.contains(x, y) {
            return false;
        }
        let [tl, tr, br, bl] = self.resolved_radii();
        let r = self.rect;
        // Only the four corner squares can cut a point away: test the
        // distance to the arc centre there, everything else is inside.
        let outside = |radius: f32, cx: f32, cy: f32| {
            let (dx, dy) = (x - cx, y - cy);
            dx * dx + dy * dy > radius * radius
        };
        if tl > 0.0 && x < r.x + tl && y < r.y + tl {
            return !outside(tl, r.x + tl, r.y + tl);
        }
        if tr > 0.0 && x > r.right() - tr && y < r.y + tr {
            return !outside(tr, r.right() - tr, r.y + tr);
        }
        if br > 0.0 && x > r.right() - br && y > r.bottom() - br {
            return !outside(br, r.right() - br, r.bottom() - br);
        }
        if bl > 0.0 && x < r.x + bl && y > r.bottom() - bl {
            return !outside(bl, r.x + bl, r.bottom() - bl);
        }
        true
    }

    /// Horizontal extent `[left, right]` inside the shape at height `y`, or
    /// `None` when `y` is outside it.
    #[must_use]
    pub fn row_extent(&self, y: f32) -> Option<(f32, f32)> {
        let r = self.rect;
        if y < r.y || y > r.bottom() || r.w <= 0.0 || r.h <= 0.0 {
            return None;
        }
        let [tl, tr, br, bl] = self.resolved_radii();
        let inset = |radius: f32, from_edge: f32| {
            if radius <= 0.0 || from_edge >= radius {
                0.0
            } else {
                let dy = radius - from_edge;
                radius - (radius * radius - dy * dy).max(0.0).sqrt()
            }
        };
        let top = y - r.y;
        let bottom = r.bottom() - y;
        let left = inset(tl, top).max(inset(bl, bottom));
        let right = inset(tr, top).max(inset(br, bottom));
        let (l, rr) = (r.x + left, r.right() - right);
        (rr > l).then_some((l, rr))
    }

    /// The outline with its rect and radii scaled by `factor`.
    #[must_use]
    pub fn scaled(&self, factor: f32) -> Self {
        Self {
            rect: Rect::new(
                self.rect.x * factor,
                self.rect.y * factor,
                self.rect.w * factor,
                self.rect.h * factor,
            ),
            radii: self.radii.map(|v| v * factor),
        }
    }
}

/// Resolve per-corner radii `[tl, tr, br, bl]` for a `w`x`h` rect.
///
/// Negative, NaN and infinite entries become 0. Uniform radii clamp to half
/// the shorter side (the historic `radius(f32)` behavior). Mixed radii use the
/// CSS `border-radius` rule: when two adjacent radii exceed the side they
/// share, all four scale by the same factor.
#[must_use]
pub fn resolve_corner_radii(radii: [f32; 4], w: f32, h: f32) -> [f32; 4] {
    let r = radii.map(|v| if v.is_finite() && v > 0.0 { v } else { 0.0 });
    if r[0] == r[1] && r[1] == r[2] && r[2] == r[3] {
        return [r[0].min((w * 0.5).min(h * 0.5)); 4];
    }
    let mut scale = 1.0_f32;
    for (sum, side) in [
        (r[0] + r[1], w),
        (r[3] + r[2], w),
        (r[0] + r[3], h),
        (r[1] + r[2], h),
    ] {
        if sum > side && sum > 0.0 {
            scale = scale.min(side / sum);
        }
    }
    r.map(|v| v * scale)
}

/// One laid-out horizontal scroll container.
#[derive(Clone, Debug, PartialEq)]
pub struct ScrollRegion {
    pub key: Option<String>,
    /// The element's box (the scroll viewport including any track strip).
    pub rect: Rect,
    /// Visible content area (box minus a reserved track strip).
    pub port: Rect,
    /// Total scrollable width (content plus horizontal padding).
    pub content_width: f32,
    /// Clamped offset applied this frame.
    pub offset_x: f32,
    /// `max(0, content_width - rect.w)`.
    pub max_offset_x: f32,
    /// Scrollbar track, present only while the content overflows.
    pub track: Option<Rect>,
    /// Visible thumb (inset applied), present only while overflowing.
    pub thumb: Option<Rect>,
    pub style: ScrollbarStyle,
    pub layer: u8,
    pub clip: Option<Rect>,
    pub clip_round: Option<RoundedClip>,
}

impl ScrollRegion {
    /// Whether the content is wider than the visible port.
    #[must_use]
    pub fn overflows(&self) -> bool {
        self.max_offset_x > 0.0
    }

    /// Visible area of the region after ancestor clips.
    #[must_use]
    pub fn visible(&self) -> Rect {
        let rect = self.rect;
        self.clip.map_or(rect, |c| intersect(rect, c))
    }

    /// True when `(x, y)` is inside the visible area (rounded clip included).
    #[must_use]
    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.visible().contains(x, y) && self.clip_round.is_none_or(|c| c.contains(x, y))
    }

    /// Thumb length and start along the track (inset border included).
    pub(crate) fn thumb_span(&self) -> Option<(f32, f32)> {
        let track = self.track?;
        Some(thumb_span(
            track.w,
            self.rect.w,
            self.content_width,
            self.offset_x,
            self.style.min_thumb,
        ))
    }
}

pub(crate) fn intersect(a: Rect, b: Rect) -> Rect {
    let x1 = a.x.max(b.x);
    let y1 = a.y.max(b.y);
    let x2 = (a.x + a.w).min(b.x + b.w);
    let y2 = (a.y + a.h).min(b.y + b.h);
    Rect::new(x1, y1, (x2 - x1).max(0.0), (y2 - y1).max(0.0))
}

/// `(length, start)` of the thumb along a track of `track_len` for a viewport
/// of `viewport_len` over `content_len`, scrolled by `offset`.
pub(crate) fn thumb_span(
    track_len: f32,
    viewport_len: f32,
    content_len: f32,
    offset: f32,
    min_len: f32,
) -> (f32, f32) {
    if track_len <= 0.0 || content_len <= 0.0 {
        return (0.0, 0.0);
    }
    let ratio = (viewport_len / content_len).clamp(0.0, 1.0);
    let len = (track_len * ratio).max(min_len).min(track_len);
    let max_offset = (content_len - viewport_len).max(0.0);
    let start = if max_offset > 0.0 {
        (track_len - len) * (offset / max_offset).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (len, start)
}

/// Width the flow children of `el` want side by side (rows) or stacked
/// (columns), padding of `el` excluded.
fn flow_extent(el: &El, depth: usize) -> f32 {
    let widths = el
        .children
        .iter()
        .filter(|c| matches!(c.style.position, Position::Flow))
        .map(|child| estimate_width(child, depth + 1));
    if el.style.direction == Direction::Row {
        let (sum, count) = widths.fold((0.0_f32, 0_usize), |(s, n), w| (s + w, n + 1));
        sum + el.style.gap * count.saturating_sub(1) as f32
    } else {
        widths.fold(0.0, f32::max)
    }
}

/// Natural width of an element for scroll content sizing (no wrapping):
/// fixed widths win, text uses the intrinsic estimate, containers sum (rows)
/// or max (columns) their flow children plus their own padding. Callers that
/// can measure text precisely should pass `scroll_content_width` instead.
///
/// `depth` is how far `el` sits below the estimate's root; containers at
/// `MAX_TREE_DEPTH` count as empty, like in layout.
fn estimate_width(el: &El, depth: usize) -> f32 {
    if let Size::Fixed(v) = el.style.width {
        return v.max(0.0);
    }
    let padding = el.style.padding.left + el.style.padding.right;
    match &el.kind {
        NodeKind::Container | NodeKind::AccessTree(_) if depth < MAX_TREE_DEPTH => {
            flow_extent(el, depth) + padding
        }
        NodeKind::Container | NodeKind::AccessTree(_) => padding,
        _ => intrinsic_size(el).0 + padding,
    }
}

/// Resolved geometry of one scroll container for a given offset request.
pub(crate) struct ScrollLayout {
    pub(crate) region: ScrollRegion,
    /// Where the children are laid out (already shifted by the offset).
    pub(crate) content: Rect,
}

pub(crate) fn scroll_layout(el: &El, rect: Rect, requested_offset: f32) -> ScrollLayout {
    let style = &el.style;
    let pad: Edges = style.padding;
    let sb = style.scrollbar.unwrap_or_default();
    let inner = rect.inset(pad);
    let measured = style
        .content_width
        .filter(|w| w.is_finite() && *w >= 0.0)
        .unwrap_or_else(|| flow_extent(el, 0));
    let content_w = measured.max(inner.w);
    let total = pad.left + content_w + pad.right;
    let max_offset = (total - rect.w).max(0.0);
    let max_offset = if max_offset < 0.5 { 0.0 } else { max_offset };
    let offset = if requested_offset.is_finite() {
        requested_offset.clamp(0.0, max_offset)
    } else {
        0.0
    };
    let overflow = max_offset > 0.0;
    let strip = if overflow && !sb.overlay {
        sb.thickness.min(rect.h).max(0.0)
    } else {
        0.0
    };
    let port = Rect::new(rect.x, rect.y, rect.w, (rect.h - strip).max(0.0));
    let content = Rect::new(
        inner.x - offset,
        inner.y,
        content_w,
        (inner.h - strip).max(0.0),
    );
    let (track, thumb) = if overflow && sb.thickness > 0.0 {
        let track = Rect::new(
            rect.x,
            rect.bottom() - sb.thickness.min(rect.h),
            rect.w,
            sb.thickness.min(rect.h),
        );
        let (len, start) = thumb_span(track.w, rect.w, total, offset, sb.min_thumb);
        let thumb = Rect::new(
            track.x + start + sb.inset,
            track.y + sb.inset,
            (len - 2.0 * sb.inset).max(1.0),
            (track.h - 2.0 * sb.inset).max(1.0),
        );
        (Some(track), Some(thumb))
    } else {
        (None, None)
    };
    ScrollLayout {
        region: ScrollRegion {
            key: el.key.as_deref().map(str::to_owned),
            rect,
            port,
            content_width: total,
            offset_x: offset,
            max_offset_x: max_offset,
            track,
            thumb,
            style: sb,
            layer: 0,
            clip: None,
            clip_round: None,
        },
        content,
    }
}
