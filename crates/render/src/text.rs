use glyphon::cosmic_text::{FeatureTag, FontFeatures};
use glyphon::{Attrs, Buffer, Metrics, Shaping, TextBounds, Weight};
use std::cell::RefCell;
use std::collections::HashMap;

use lumen_input::spans::{self, Count, Span};

use crate::fonts::{family_for, font_system, ui_family_override};
use crate::hash::{KeyState, fnv_bytes};
use lumen_ui::{Color, FontWeight, RoundedClip, Scene, TextPrimitive};

/// Counters for the per-thread text-measure cache, for perf regression tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MeasureStats {
    /// `measure_text*` calls that reached the cache (not the degenerate fast paths).
    pub calls: u64,
    /// Calls that had to shape the text.
    pub misses: u64,
    /// Times the cache dropped entries to stay bounded.
    pub evictions: u64,
}

/// The shared width cache lives in `lumen-input` so layout, hit testing and
/// accessibility use the exact entries the renderer fills. This is only the
/// shaping scratch buffer for misses.
struct MeasureState {
    scratch: Option<Buffer>,
}

impl MeasureState {
    fn new() -> Self {
        Self { scratch: None }
    }

    fn width(
        &mut self,
        text: &str,
        size: f32,
        mono: bool,
        weight: u16,
        family: Option<&str>,
    ) -> f32 {
        let size = safe_font_size(size);
        let line_height = (size * 1.35).ceil().max(size);
        let mut fonts = font_system();
        // One scratch buffer per thread: a miss resets and reshapes it instead of
        // allocating a new line table every time.
        let metrics = Metrics::new(size, line_height);
        let buffer = self
            .scratch
            .get_or_insert_with(|| Buffer::new(&mut fonts, metrics));
        buffer.set_metrics(metrics);
        let lines = text.split('\n').count().max(1) as f32;
        buffer.set_size(None, Some(line_height * lines + 1.0));
        let attrs = Attrs::new()
            .family(family_for(&fonts, mono, family))
            .weight(Weight(weight))
            .font_features(if mono {
                plain_features()
            } else {
                FontFeatures::new()
            });
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut fonts, false);
        buffer
            .layout_runs()
            .map(|run| run.line_w)
            .fold(0.0_f32, f32::max)
    }
}

/// Shaping features with ligatures and contextual alternates off: `=>`, `->` and `!=` stay plain
/// glyph pairs, so that code reads as typed.
pub(crate) fn plain_features() -> FontFeatures {
    let mut features = FontFeatures::new();
    for tag in [
        FeatureTag::STANDARD_LIGATURES,
        FeatureTag::CONTEXTUAL_LIGATURES,
        FeatureTag::CONTEXTUAL_ALTERNATES,
        FeatureTag::DISCRETIONARY_LIGATURES,
    ] {
        features.disable(tag);
    }
    features
}

thread_local! {
    static MEASURE: RefCell<MeasureState> = RefCell::new(MeasureState::new());
}

fn shape_width(text: &str, size: f32, mono: bool, weight: u16, family: Option<&str>) -> f32 {
    let _span = spans::span(Span::Shape);
    spans::count(Count::Shaped);
    MEASURE.with(|state| state.borrow_mut().width(text, size, mono, weight, family))
}

/// Measure rendered text width using the same fonts and shaping as the renderer.
#[must_use]
pub fn measure_text(text: &str, size: f32, mono: bool, bold: bool) -> f32 {
    let weight = if bold { 700 } else { 400 };
    measure_text_weight_value(text, size, mono, weight)
}

/// Measure rendered text width at an exact font weight.
#[must_use]
pub fn measure_text_weight(text: &str, size: f32, mono: bool, weight: FontWeight) -> f32 {
    measure_text_weight_value(text, size, mono, weight.value())
}

/// [`measure_text_weight`] for a numeric CSS weight.
#[must_use]
pub fn measure_text_numeric(text: &str, size: f32, mono: bool, weight: u16) -> f32 {
    measure_text_weight_value(text, size, mono, weight)
}

fn measure_text_weight_value(text: &str, size: f32, mono: bool, weight: u16) -> f32 {
    // Measured as it will be drawn (`El::text` raises small Hangul).
    let size = lumen_ui::scale::drawn_size(text, size);
    measure_text_weight_family(text, size, mono, weight, None)
}

/// Width at an exact weight in a named font family. Unknown or empty names shape
/// with the default mono or proportional face.
fn measure_text_weight_family(
    text: &str,
    size: f32,
    mono: bool,
    weight: u16,
    family: Option<&str>,
) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let family = family.or_else(|| (!mono).then(ui_family_override).flatten());
    lumen_input::measure_text_cached_with_family(text, size, mono, weight, family, || {
        shape_width(text, size, mono, weight, family)
    })
}

/// Width of `text` in a named font family, regular or bold.
#[must_use]
pub fn measure_text_in_family(text: &str, size: f32, mono: bool, bold: bool, family: &str) -> f32 {
    let weight = if bold { 700 } else { 400 };
    let family = (!family.is_empty()).then_some(family);
    measure_text_weight_family(text, size, mono, weight, family)
}

/// Snapshot of this thread's measure-cache counters. The shared cache's
/// `(hits, misses, entries)` is also available as
/// [`lumen_input::TextMeasureCache::stats`].
#[must_use]
pub fn measure_stats() -> MeasureStats {
    let (hits, misses, _) = lumen_input::TextMeasureCache::stats();
    MeasureStats {
        calls: hits + misses,
        misses,
        evictions: lumen_input::TextMeasureCache::evictions(),
    }
}

/// Reset this thread's measure-cache counters (the cache itself is kept).
pub fn reset_measure_stats() {
    lumen_input::TextMeasureCache::reset_stats();
}

/// Offset of a shaped run from the top left of its box. A single-line run in a
/// box taller than its line sits on the box's centre line (capitals ride above
/// the middle of a line box, so an odd spare rounds down the screen), and a
/// centred label with a few px of measuring slack is centred on its glyphs.
pub(crate) fn ink_offset(text: &TextPrimitive, buffer: &Buffer) -> (f32, f32) {
    if text.wrap || text.content.contains('\n') {
        return (0.0, 0.0);
    }
    let spare = text.rect.h - buffer.metrics().line_height;
    let dy = (spare * 0.5).ceil().max(0.0);
    let dx = buffer.layout_runs().next().map_or(0.0, |run| {
        let slack = text.rect.w - run.line_w;
        if !text.ellipsis && slack > 0.0 && slack <= text.ink_slack {
            (slack * 0.5).round()
        } else {
            0.0
        }
    });
    (dx, dy)
}

/// Where the capitals of a single-line UI text run are optically centred, in px
/// below the top of its line box: baseline minus half the cap height of the
/// face the renderer picks.
#[must_use]
pub fn cap_center(size: f32) -> f32 {
    let size = safe_font_size(size);
    let line_height = lumen_ui::scale::line_height(size).max(size);
    let ui = ui_family_override();
    let mut fonts = font_system();
    let attrs = Attrs::new().family(family_for(&fonts, false, ui));
    let mut buffer = Buffer::new(&mut fonts, Metrics::new(size, line_height));
    buffer.set_text("H", &attrs, Shaping::Advanced, None);
    buffer.shape_until_scroll(&mut fonts, false);
    let Some((baseline, font_id, weight)) = buffer.layout_runs().next().and_then(|run| {
        let glyph = run.glyphs.first()?;
        Some((run.line_y, glyph.font_id, glyph.font_weight))
    }) else {
        return line_height * 0.5;
    };
    let cap = fonts.get_font(font_id, weight).and_then(|font| {
        let metrics = font.metrics();
        let units = f32::from(metrics.units_per_em.max(1));
        metrics.cap_height.map(|cap| cap * size / units)
    });
    cap.map_or(line_height * 0.5, |cap| baseline - cap * 0.5)
}

/// Shorten `text` with a trailing `…` so it renders within `max_width`.
///
/// The cut always lands on a grapheme-cluster boundary, so ZWJ emoji, flags,
/// combining marks, and Hangul syllables are never split. Text that already
/// fits is returned unchanged; when not even the ellipsis fits the result is
/// empty.
#[must_use]
pub fn ellipsize_to_width(text: &str, size: f32, mono: bool, bold: bool, max_width: f32) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    if !max_width.is_finite() || max_width <= 0.0 {
        return String::new();
    }
    if measure_text(text, size, mono, bold) <= max_width {
        return text.to_owned();
    }
    let mut ends: Vec<usize> = Vec::with_capacity(text.len().min(1024));
    ends.extend(
        text.grapheme_indices(true)
            .map(|(start, grapheme)| start + grapheme.len()),
    );
    // One candidate buffer for every probe of the binary search (a fresh `String` per
    // probe cost ~14 allocations per call).
    let mut candidate = String::with_capacity(text.len() + 3);
    let mut fits = |count: usize| {
        let end = if count == 0 { 0 } else { ends[count - 1] };
        candidate.clear();
        candidate.push_str(&text[..end]);
        candidate.push('…');
        measure_text(&candidate, size, mono, bold) <= max_width
    };
    if !fits(0) {
        return String::new();
    }
    let (mut lo, mut hi) = (0usize, ends.len());
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let end = if lo == 0 { 0 } else { ends[lo - 1] };
    let mut out = String::with_capacity(end + '…'.len_utf8());
    out.push_str(&text[..end]);
    out.push('…');
    out
}

/// Size the buffer for `text`: unbounded single line by default; a box width
/// (and, for `ellipsis`, `…` at the cut) when the text wraps or is truncated.
pub(crate) fn shape_box(buffer: &mut Buffer, text: &TextPrimitive) {
    use glyphon::Wrap;
    use glyphon::cosmic_text::{Ellipsize, EllipsizeHeightLimit};
    if !(text.wrap || text.ellipsis) {
        buffer.set_size(None, Some(text.rect.h.max(1.0)));
        return;
    }
    let lines = match (text.wrap, text.max_lines) {
        (true, 0) => None,
        (true, n) => Some(usize::from(n)),
        (false, _) => Some(1),
    };
    buffer.set_wrap(if text.wrap {
        Wrap::WordOrGlyph
    } else {
        Wrap::None
    });
    if text.ellipsis {
        let limit = lines.map_or(
            EllipsizeHeightLimit::Height(text.rect.h.max(1.0)),
            EllipsizeHeightLimit::Lines,
        );
        buffer.set_ellipsize(Ellipsize::End(limit));
    }
    buffer.set_size(Some(text.rect.w.max(1.0)), Some(text.rect.h.max(1.0)));
}

pub(crate) struct CachedText {
    pub(crate) buffer: Buffer,
    pub(crate) generation: u64,
}

pub(crate) fn safe_font_size(size: f32) -> f32 {
    if size.is_finite() && size > 0.0 {
        size
    } else {
        1.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct TextKey {
    pub(crate) hash: u64,
    pub(crate) len: u64,
    pub(crate) size: u32,
    pub(crate) height: u32,
    pub(crate) mono: bool,
    pub(crate) no_ligatures: bool,
    /// FNV hash of the named family, `0` for the default face.
    pub(crate) family: u64,
    pub(crate) weight: u16,
    pub(crate) italic: bool,
    /// Wrapping/ellipsis shape the buffer to the box width, so the width is part
    /// of the key for those texts only (0 otherwise: plain text keeps its entries).
    pub(crate) wrap_width: u32,
    pub(crate) wrap: bool,
    pub(crate) max_lines: u16,
    pub(crate) ellipsis: bool,
}

/// Emit the horizontal bands of `bounds` that follow the rounded outline of
/// `clip` (one pixel row at a time, equal rows merged). glyphon can only
/// scissor to rectangles, so a staircase along the corner arcs is the closest
/// it gets; the middle of the shape stays one band. Rows outside the shape
/// are dropped.
fn for_each_rounded_band(bounds: TextBounds, clip: &RoundedClip, mut emit: impl FnMut(TextBounds)) {
    let mut pending: Option<TextBounds> = None;
    for row in bounds.top..bounds.bottom {
        let Some((left, right)) = clip.row_extent(row as f32 + 0.5) else {
            continue;
        };
        let left = bounds.left.max(left.ceil() as i32);
        let right = bounds.right.min(right.floor() as i32);
        if right <= left {
            continue;
        }
        match &mut pending {
            Some(last) if last.bottom == row && last.left == left && last.right == right => {
                last.bottom = row + 1;
            }
            _ => {
                if let Some(done) = pending.replace(TextBounds {
                    left,
                    top: row,
                    right,
                    bottom: row + 1,
                }) {
                    emit(done);
                }
            }
        }
    }
    if let Some(done) = pending {
        emit(done);
    }
}

/// One text area to hand to glyphon, resolved from `scene.texts[text]`: the
/// renderer stores these in a reused buffer instead of building a `Vec<TextArea>`
/// (and a `Vec<TextBounds>` per rounded clip) on every frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TextAreaSpec {
    pub(crate) text: u32,
    pub(crate) bounds: TextBounds,
}

/// Everything glyphon turns into one text area's vertices: equal lists (at an equal target size)
/// mean equal glyph data, so the renderers keep what they prepared last.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct PreparedArea {
    /// Index of the layer's glyph renderer.
    pub(crate) renderer: usize,
    pub(crate) key: TextKey,
    pub(crate) left: f32,
    pub(crate) top: f32,
    pub(crate) bounds: TextBounds,
    pub(crate) color: Color,
}

/// Fill `out` with the text areas of `scene` on `layer`. Allocations reuse `out`'s
/// capacity; no temporary vectors are built per text.
pub(crate) fn collect_text_areas(
    scene: &Scene,
    text_keys: &[TextKey],
    text_cache: &HashMap<TextKey, CachedText, KeyState>,
    layer: u8,
    out: &mut Vec<TextAreaSpec>,
) {
    out.clear();
    for (index, (text, key)) in scene.texts.iter().zip(text_keys.iter()).enumerate() {
        if text.layer != layer {
            continue;
        }
        if !text.rect.is_finite() {
            continue;
        }
        if !text_cache.contains_key(key) {
            continue;
        }
        let mut left = (text.rect.x - 2.0).floor() as i32;
        let mut top = (text.rect.y - 2.0).floor() as i32;
        let mut right = text.rect.right().ceil() as i32 + 24;
        let mut bottom = text.rect.bottom().ceil() as i32 + 6;
        if let Some(clip) = text.clip {
            if !clip.is_finite() {
                continue;
            }
            left = left.max(clip.x.floor() as i32);
            top = top.max(clip.y.floor() as i32);
            right = right.min((clip.x + clip.w).ceil() as i32);
            bottom = bottom.min((clip.y + clip.h).ceil() as i32);
        }
        if right <= left || bottom <= top {
            continue;
        }
        let bounds = TextBounds {
            left,
            top,
            right,
            bottom,
        };
        let text_index = index as u32;
        match text.clip_round {
            Some(round) if round.resolved_radii().iter().any(|r| *r > 0.0) => {
                for_each_rounded_band(bounds, &round, |band| {
                    out.push(TextAreaSpec {
                        text: text_index,
                        bounds: band,
                    });
                });
            }
            _ => out.push(TextAreaSpec {
                text: text_index,
                bounds,
            }),
        }
    }
}

pub(crate) fn text_key(text: &TextPrimitive) -> TextKey {
    TextKey {
        hash: fnv_bytes(text.content.as_bytes()),
        len: text.content.len() as u64,
        size: text.size.to_bits(),
        height: text.rect.h.to_bits(),
        mono: text.mono,
        no_ligatures: text.no_ligatures,
        family: text
            .family
            .as_deref()
            .or_else(|| (!text.mono).then(ui_family_override).flatten())
            .map_or(0, |name| fnv_bytes(name.as_bytes())),
        weight: text.weight.value(),
        italic: text.italic,
        wrap_width: if text.wrap || text.ellipsis {
            text.rect.w.to_bits()
        } else {
            0
        },
        wrap: text.wrap,
        max_lines: text.max_lines,
        ellipsis: text.ellipsis,
    }
}

#[cfg(test)]
mod ligature_tests {
    use super::*;
    use lumen_ui::{El, NodeKind};

    #[test]
    fn plain_features_switch_every_ligature_table_off() {
        let features = plain_features();
        let tags: Vec<_> = features
            .features
            .iter()
            .map(|f| (*f.tag.as_bytes(), f.value))
            .collect();
        for tag in [b"liga", b"clig", b"calt", b"dlig"] {
            assert!(tags.contains(&(*tag, 0)), "{tags:?}");
        }
    }

    #[test]
    fn mono_text_is_marked_without_ligatures_and_prose_is_not() {
        let mono = El::mono("=>", 12.0, Color::rgb(255, 255, 255));
        let NodeKind::Text(spec) = &mono.kind else {
            panic!("mono is a text node");
        };
        assert!(spec.mono && spec.no_ligatures);
        let prose = El::text("=>", 12.0, Color::rgb(255, 255, 255));
        let NodeKind::Text(spec) = &prose.kind else {
            panic!("text is a text node");
        };
        assert!(!spec.no_ligatures);
    }

    #[test]
    fn arrows_keep_one_cell_per_glyph_in_the_mono_face() {
        let pair = measure_text("=>", 12.0, true, false);
        let single = measure_text("=", 12.0, true, false);
        assert!((pair - 2.0 * single).abs() < 0.01, "{pair} vs {single}");
    }
}
